//! QDEV and private QTST. One optional spend per block. All amounts are atoms.
pub mod invite;
pub mod payout;
pub mod recovery;
pub mod rewards;
pub mod sheet;
mod shared;
pub use shared::{check_tone, sine_digest, Queue, Share, Verify, NO_TONE, SOLFEGGIO};
use qoin_crypto::{check, lock, public, sign, Secret, ML};
pub use qoin_pow::Worker as Verifier;
use qoin_pow::{decode, encode, Worker, BITS, FLOOR, START};
pub use qoin_primitives::mainnet_id;
pub use qoin_primitives::om::network as om_id;
pub use qoin_primitives::om::rehearsal_network as rehearsal_id;
fn monetary_network(net: Hash) -> bool {
    net == mainnet_id() || shared_network(net)
}
/// Networks that share each coinbase over a 12-track window: 80/20 on the OM
/// anchor, 65/20/10/5 on the fair-launch networks (see rewards::Parts).
pub fn shared_network(net: Hash) -> bool {
    net == om_id() || fair_network(net)
}
/// Networks on the fair-launch rules: OM-REHEARSAL and a loaded charter chain.
pub fn fair_network(net: Hash) -> bool {
    net == rehearsal_id() || genesis_network(net)
}
/// The private test chain of the genesis charter this process loaded, if any.
pub fn genesis_network(net: Hash) -> bool {
    genesis::network() == Some(net)
}
/// Charter chains and QOIN mainnet can raise difficulty (300 s minimum, 330 s
/// aim, one-hour half-life). The older test networks keep the original pace.
fn pace(net: Hash) -> Pace {
    if genesis_network(net) || net == mainnet_id() { STEERED_PACE } else { ORIGINAL_PACE }
}
/// QOIN mainnet's first two blocks need about 262,000 hashes each, not the
/// test chains' 8, so a chain hours old can't be rewritten on one CPU core
/// in seconds. ASERT moves it from there.
pub const MAINNET_START: u64 = 0x1e40_0000;
fn start(net: Hash) -> u64 {
    if net == mainnet_id() { MAINNET_START } else { START }
}
/// No QOIN mainnet genesis is pinned yet. Make one only after review, and pin
/// its full bytes here.
const MAINNET_GENESIS: Option<&str> = None;
/// Load the charter file named by QOIN_CHARTER.
pub fn load_charter() -> Result<&'static genesis::Charter, String> {
    use std::io::Read;
    let path = std::env::var_os("QOIN_CHARTER").ok_or("set QOIN_CHARTER to the genesis charter file")?;
    let mut raw = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(genesis::MAX_BYTES as u64 + 1).read_to_end(&mut raw))
        .map_err(|e| format!("charter: {e}"))?;
    Ok(genesis::activate(&raw)?)
}
pub(crate) fn shared_magic(magic: [u8; 4]) -> bool {
    magic == OM_MAGIC || fair_magic(magic)
}
pub(crate) fn fair_magic(magic: [u8; 4]) -> bool {
    magic == REHEARSAL_MAGIC || magic == GENESIS_MAGIC
}
pub(crate) fn fair_net_magic(net: Hash) -> [u8; 4] {
    if genesis_network(net) { GENESIS_MAGIC } else { REHEARSAL_MAGIC }
}
pub fn phased(net: Hash) -> bool {
    net == qtst() || monetary_network(net)
}
/// Earliest genesis time a phased network accepts: 2026-12-17 00:00 UTC, the
/// QTST launch floor. ASERT measures every later block against its genesis
/// time, so a backdated genesis would make the chain look years behind
/// schedule and leave difficulty at its easiest for good.
pub const GENESIS_FLOOR: u64 = 1_797_465_600;
/// Latest time any block may carry: 9999-12-31 23:59:59 UTC. Anything later
/// cannot be fed to the difficulty math and would leave the chain stuck.
pub const MAX_TIMESTAMP: u64 = 253_402_300_799;
/// How far a new block may run ahead of the receiving node's own clock.
/// Phased networks allow none; the fixed-difficulty dev networks allow two
/// minutes. Only the node's own clock counts: peers cannot shift it.
pub fn max_future_drift(net: Hash) -> u64 {
    if phased(net) { 0 } else { 120 }
}
/// Admission check against the receiving node's clock. Not part of
/// `State::verify`, which must give every node the same answer.
pub fn check_clock(timestamp: u64, clock: u64, drift: u64) -> R<()> {
    if timestamp > clock.saturating_add(drift) {
        return Err("future timestamp");
    }
    Ok(())
}
/// Normal anchored payments must use one of the last 3 block hashes.
pub const SPEND_WINDOW: usize = 3;
/// SINEd payments may use any of the last 288 block hashes (24 hours at 300 s).
pub const SINE_WINDOW: usize = 288;
/// Wire marker that follows the suite id in a SINEd payment.
pub const SINE_MARK: u8 = b'S';
/// Networks that accept SINEd payments: the zero-value test chains only.
pub fn sine_network(net: Hash) -> bool {
    net == qtst() || fair_network(net)
}
pub use qoin_pow::{qtst, work};
use qoin_primitives::asert::{paced_target, Pace, ORIGINAL_PACE, STEERED_PACE, U256};
use qoin_primitives::{genesis, hash, header::*, monetary::*, Hash};
use imbl::OrdMap;
pub type R<T> = Result<T, &'static str>;
pub const EMPTY: Hash = [0; 32];
pub fn parse_hash(s: &str) -> R<Hash> {
    hex::decode(s)
        .map_err(|_| "hex")?
        .try_into()
        .map_err(|_| "32-byte hash required")
}
fn take<const N: usize>(b: &mut &[u8]) -> R<[u8; N]> {
    let part = b.get(..N).ok_or("truncated")?;
    *b = &b[N..];
    Ok(part.try_into().unwrap())
}
#[derive(Clone, Debug)]
pub struct Payment {
    pub anchor: Option<Hash>,
    pub input: Hash,
    pub recipient: Hash,
    pub amount: u64,
    pub fee: u64,
    pub key: Vec<u8>,
    pub sig: Vec<u8>,
    /// SINEd payment: signed under its own tag and allowed the long anchor window.
    pub sine: bool,
}

/// Input marker for a lesson-pack record: a zero-value entry, signed by a named
/// wallet, that stores the id of a signed FrostWAIV lesson pack. No coin can
/// have this id, so a record never spends anything.
pub fn lesson_input() -> Hash {
    hash(&[b"QOIN/LESSON/1".as_slice()])
}
/// Lesson records are on for QDEV and QTST only. QOIN, OM and the rehearsal
/// keep their rules unchanged until an owner turns them on there.
pub fn lessons_enabled(net: Hash) -> bool {
    !monetary_network(net)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lesson {
    pub signer: Hash,
    pub height: u64,
}

pub fn name_code(name: &str) -> R<Hash> {
    let label = name.strip_suffix(".qoin.me").ok_or("use name.qoin.me")?;
    if !(1..=32).contains(&label.len())
        || label.starts_with('-')
        || label.ends_with('-')
        || label.starts_with("xn--")
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("Use 1-32 lowercase ASCII letters, digits or internal hyphens");
    }
    let mut code = EMPTY;
    code[..label.len()].copy_from_slice(label.as_bytes());
    Ok(code)
}
impl Payment {
    pub fn register(anchor: Hash, sk: &Secret, name: &str) -> R<Self> {
        Self::window(anchor, sk, EMPTY, name_code(name)?, 0, 0)
    }
    pub fn register_network(net: &Hash, anchor: Hash, sk: &Secret, name: &str) -> R<Self> {
        if *net == EMPTY || anchor == EMPTY {
            return Err("empty network or anchor");
        }
        Self::signed(net, sk, EMPTY, name_code(name)?, 0, 0, Some(anchor))
    }
    /// Records a FrostWAIV lesson pack id. The anchor must be one of the last
    /// three blocks, like a name registration.
    pub fn lesson(net: &Hash, anchor: Hash, sk: &Secret, pack: Hash) -> R<Self> {
        if *net == EMPTY || anchor == EMPTY || pack == EMPTY {
            return Err("empty network, anchor or lesson pack");
        }
        if !lessons_enabled(*net) {
            return Err("lesson records are off on this network");
        }
        Self::signed(net, sk, lesson_input(), pack, 0, 0, Some(anchor))
    }
    pub fn lesson_record(&self) -> R<Option<Hash>> {
        if self.input != lesson_input() {
            return Ok(None);
        }
        if self.anchor.is_none() || self.recipient == EMPTY || self.amount != 0 || self.fee != 0 {
            return Err("invalid lesson record");
        }
        Ok(Some(self.recipient))
    }
    pub fn registration(&self) -> R<Option<(String, Hash)>> {
        if self.input != EMPTY || self.anchor.is_none() {
            return Ok(None);
        }
        let label = std::str::from_utf8(&self.recipient)
            .map_err(|_| "bad handle")?
            .trim_end_matches('\0');
        let name = format!("{label}.qoin.me");
        if name_code(&name)? != self.recipient || self.amount != 0 || self.fee != 0 {
            return Err("invalid registration");
        }
        Ok(Some((name, lock(ML, &self.key)?)))
    }

    pub fn issue(
        net: &Hash,
        sk: &Secret,
        input: Hash,
        recipient: Hash,
        amount: u64,
        fee: u64,
    ) -> R<Self> {
        if phased(*net) {
            return Err("network needs a block anchor");
        }
        Self::signed(net, sk, input, recipient, amount, fee, None)
    }
    pub fn window(
        anchor: Hash,
        sk: &Secret,
        input: Hash,
        recipient: Hash,
        amount: u64,
        fee: u64,
    ) -> R<Self> {
        if anchor == EMPTY {
            return Err("empty anchor");
        }
        Self::signed(&qtst(), sk, input, recipient, amount, fee, Some(anchor))
    }
    pub fn spend_mainnet(
        anchor: Hash,
        sk: &Secret,
        input: Hash,
        to: Hash,
        amount: u64,
        fee: u64,
    ) -> R<Self> {
        if anchor == EMPTY || input == EMPTY || to == EMPTY || amount == 0 {
            return Err("invalid spend");
        }
        Self::signed(&mainnet_id(), sk, input, to, amount, fee, Some(anchor))
    }
    /// A spend meant to travel by sound. It stays valid while its anchor is one
    /// of the last SINE_WINDOW block hashes, so it can be mined hours later.
    pub fn sine(
        net: &Hash,
        anchor: Hash,
        sk: &Secret,
        input: Hash,
        to: Hash,
        amount: u64,
        fee: u64,
    ) -> R<Self> {
        if !sine_network(*net) {
            return Err("network does not accept SINEd payments");
        }
        if anchor == EMPTY || input == EMPTY || to == EMPTY || amount == 0 {
            return Err("invalid spend");
        }
        let mut p = Self {
            anchor: Some(anchor),
            input,
            recipient: to,
            amount,
            fee,
            key: public(ML, sk)?,
            sig: vec![],
            sine: true,
        };
        p.sig = sign(ML, sk, &p.message(net))?;
        Ok(p)
    }
    pub fn verify_spend_signature(&self, net: &Hash, owner: Hash) -> R<()> {
        if self.input == EMPTY
            || self.anchor.is_none()
            || self.recipient == EMPTY
            || self.amount == 0
            || lock(ML, &self.key)? != owner
        {
            return Err("invalid spend or owner");
        }
        check(ML, &self.key, &self.message(net), &self.sig)
    }
    fn signed(
        net: &Hash,
        sk: &Secret,
        input: Hash,
        recipient: Hash,
        amount: u64,
        fee: u64,
        anchor: Option<Hash>,
    ) -> R<Self> {
        let mut p = Self {
            anchor,
            input,
            recipient,
            amount,
            fee,
            key: public(ML, sk)?,
            sig: vec![],
            sine: false,
        };
        p.sig = sign(ML, sk, &p.message(net))?;
        Ok(p)
    }
    fn message(&self, net: &Hash) -> Hash {
        hash(&[
            if self.input == lesson_input() {
                b"QOIN_LESSON_V1"
            } else if payout::is_input(&self.input) {
                b"QOIN_PAYOUT_V1"
            } else if self.input == recovery::guard_input() {
                b"QOIN_GUARD_V1"
            } else if self.sine {
                b"QOIN_SINE_V1"
            } else if self.anchor.is_some() && self.input == EMPTY {
                b"QTST_NAME_V1"
            } else if self.anchor.is_some() {
                b"QTST_TX_V1"
            } else {
                b"QDEV_TX_V2"
            },
            self.anchor.as_ref().map_or(&[][..], |a| a.as_slice()),
            net,
            &ML.to_be_bytes(),
            &self.input,
            &self.recipient,
            &self.amount.to_le_bytes(),
            &self.fee.to_le_bytes(),
            &self.key,
        ])
    }
    pub fn bytes(&self) -> Vec<u8> {
        [
            &ML.to_be_bytes()[..],
            if self.sine { &[SINE_MARK][..] } else { &[][..] },
            self.anchor.as_ref().map_or(&[][..], |a| a.as_slice()),
            &self.input,
            &self.recipient,
            &self.amount.to_le_bytes(),
            &self.fee.to_le_bytes(),
            &self.key,
            &self.sig,
        ]
        .concat()
    }
    pub fn parse(mut b: &[u8]) -> R<Self> {
        if !matches!(b.len(), 7301 | 7333 | 7334) || take::<2>(&mut b)? != ML.to_be_bytes() {
            return Err("payment size or suite");
        }
        let sine = b.len() == 7332;
        if sine && take::<1>(&mut b)? != [SINE_MARK] {
            return Err("payment size or suite");
        }
        let p = Self {
            sine,
            anchor: if b.len() == 7331 {
                Some(take(&mut b)?)
            } else {
                None
            },
            input: take(&mut b)?,
            recipient: take(&mut b)?,
            amount: u64::from_le_bytes(take(&mut b)?),
            fee: u64::from_le_bytes(take(&mut b)?),
            key: take::<2592>(&mut b)?.to_vec(),
            sig: b.to_vec(),
        };
        if p.sine && (p.anchor.is_none() || p.input == EMPTY) {
            return Err("SINEd payment needs an anchor and an input");
        }
        if p.sine && p.input == lesson_input() {
            return Err("lesson records cannot be SINEd");
        }
        p.approval()?;
        Ok(p)
    }
    pub fn id(&self, net: &Hash) -> Hash {
        hash(&[b"QDEV_TXID", net, &self.bytes()])
    }
}
#[derive(Clone, Debug)]
pub struct Block {
    pub salt: Hash,
    pub h: TapeAHeader,
    pub miner: Hash,
    pub payout: u64,
    shares: Vec<Share>,
    verifiers: Vec<Verify>,
    /// OM-REHEARSAL: solfeggio index the block winner's wallet was made under.
    pub tone: u8,
    pub tx: Option<Payment>,
    /// A recovery record, in place of a payment. A block carries at most one of the two.
    pub recovery: Option<recovery::Recovery>,
}
impl Block {
    pub fn bytes(&self) -> Vec<u8> {
        [
            &self.h.to_bytes()[..],
            &self.miner,
            &self.payout.to_le_bytes(),
            if matches!(self.h.magic, TESTNET_MAGIC | MAINNET_MAGIC | OM_MAGIC | REHEARSAL_MAGIC | GENESIS_MAGIC) {
                &self.salt[..]
            } else {
                &[]
            },
            &self.share_bytes(),
            if fair_magic(self.h.magic) { std::slice::from_ref(&self.tone) } else { &[] },
            &self.verifier_bytes(),
            &self.tx.as_ref().map_or(vec![], Payment::bytes),
            &self.recovery.as_ref().map_or(vec![], recovery::Recovery::bytes),
        ]
        .concat()
    }
    pub fn parse(mut b: &[u8]) -> R<Self> {
        let raw = take::<104>(&mut b)?;
        let h = TapeAHeader::parse(
            &raw,
            if raw[..4] == OM_MAGIC {
                OM_MAGIC
            } else if raw[..4] == REHEARSAL_MAGIC {
                REHEARSAL_MAGIC
            } else if raw[..4] == GENESIS_MAGIC {
                GENESIS_MAGIC
            } else if raw[..4] == MAINNET_MAGIC {
                MAINNET_MAGIC
            } else if raw[..4] == TESTNET_MAGIC {
                TESTNET_MAGIC
            } else {
                DEV_MAGIC
            },
        )
        .ok_or("bad header")?;
        let miner = take(&mut b)?;
        let payout = u64::from_le_bytes(take(&mut b)?);
        let salt = if matches!(h.magic, TESTNET_MAGIC | MAINNET_MAGIC | OM_MAGIC | REHEARSAL_MAGIC | GENESIS_MAGIC) {
            take(&mut b)?
        } else {
            EMPTY
        };
        let shares = if shared_magic(h.magic) { shared::parse(&mut b, h.magic)? } else { vec![] };
        let tone = if fair_magic(h.magic) { take::<1>(&mut b)?[0] } else { shared::NO_TONE };
        let verifiers = if fair_magic(h.magic) { shared::parse_verifiers(&mut b)? } else { vec![] };
        let (tx, recovery) = if b.is_empty() {
            (None, None)
        } else if recovery::is_recovery(b) {
            (None, Some(recovery::Recovery::parse(b)?))
        } else {
            (Some(Payment::parse(b)?), None)
        };
        Ok(Self {
            h,
            shares,
            verifiers,
            tone,
            salt,
            miner,
            payout,
            tx,
            recovery,
        })
    }
    pub fn coinbase(&self, net: &Hash) -> Hash {
        hash(&[
            b"QDEV_CB",
            net,
            &self.h.height.to_le_bytes(),
            &self.h.prev_block_id,
            &self.miner,
            &self.payout.to_le_bytes(),
        ])
    }
    pub fn wave_network(&self) -> Hash {
        if self.h.magic == GENESIS_MAGIC {
            // Without its charter such a block belongs to no known network.
            genesis::network().unwrap_or(EMPTY)
        } else if self.h.magic == REHEARSAL_MAGIC {
            rehearsal_id()
        } else if matches!(self.h.magic, MAINNET_MAGIC | OM_MAGIC) {
            if self.h.magic == OM_MAGIC { om_id() } else { mainnet_id() }
        } else {
            qtst()
        }
    }
    fn wave_domain(&self) -> &'static [u8] {
        if matches!(self.h.magic, MAINNET_MAGIC | OM_MAGIC | REHEARSAL_MAGIC | GENESIS_MAGIC) {
            b"QOIN_PART_A_V4"
        } else {
            b"QTST_PART_A_V4"
        }
    }
    pub fn wave_seed(&self) -> Hash {
        if self.h.magic == DEV_MAGIC {
            return self.h.block_id();
        }
        let mut seed = hash(&[
            if matches!(self.h.magic, MAINNET_MAGIC | OM_MAGIC | REHEARSAL_MAGIC | GENESIS_MAGIC) {
                b"QOIN_WAVE_V4"
            } else {
                b"QTST_WAVE_V4"
            },
            &self.wave_network(),
            &self.h.prev_block_id,
            &self.h.height.to_le_bytes(),
            &self.h.timestamp.to_le_bytes(),
            &self.h.compact_target_u64.to_le_bytes(),
            &self.base_root(&self.wave_network()),
        ]);
        // A charter chain's first block plays the charter's tone.
        if self.h.magic == GENESIS_MAGIC && self.h.height == 0 {
            if let Some(charter) = genesis::active() {
                qoin_primitives::tape_b::name_tone(&mut seed, charter.tone_hz());
            }
        }
        seed
    }
    pub fn seal(&mut self, salt: Hash, digest: Hash) {
        self.salt = salt;
        self.h.tx_merkle_root = hash(&[self.wave_domain(), &self.wave_seed(), &digest, &salt]);
    }
    fn root(&self, net: &Hash) -> Hash {
        if self.salt == EMPTY {
            return self.base_root(net);
        }
        let seed = self.wave_seed();
        hash(&[
            self.wave_domain(),
            &seed,
            &qoin_primitives::tape_b::WaveHalf::full(seed, false),
            &self.salt,
        ])
    }
    fn base_root(&self, net: &Hash) -> Hash {
        let mut cb = self.coinbase(net);
        if shared_magic(self.h.magic) {
            cb = hash(&[b"QOIN/SHARED/1", &cb, &self.share_bytes()]);
        }
        if fair_magic(self.h.magic) {
            cb = hash(&[b"QOIN/VERIFIED/1", &cb, &self.verifier_bytes()]);
            cb = hash(&[b"QOIN/TONE/1", &cb, &[self.tone]]);
        }
        match (&self.tx, &self.recovery) {
            (Some(t), _) => hash(&[b"QDEV_MERKLE", &cb, &t.id(net)]),
            (None, Some(r)) => hash(&[b"QOIN_RECOVERY_MERKLE", &cb, &r.id(net)]),
            (None, None) => cb,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coin {
    pub owner: Hash,
    pub value: u64,
    pub unlock: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub net: Hash,
    pub next: u64,
    pub parent: Hash,
    pub issued: u64,
    /// Shared between states, so keeping one per block costs only its changes.
    pub coins: OrdMap<Hash, Coin>,
    /// Sum of `coins`, so conservation is checked without adding them all up.
    held: u64,
    pub timestamp: u64,
    pub chainwork: u64,
    pub names: OrdMap<String, Hash>,
    pub lessons: OrdMap<Hash, Lesson>,
    /// Newest first: recent[0] is the parent. Holds SINE_WINDOW hashes.
    recent: Vec<Hash>,
    first_time: u64,
    window: rewards::Window,
    /// Atoms issued but held for AI trainers. Consensus has no way to spend
    /// them except by a payout three named keys approve (payout.rs), and never
    /// judges AI work. Fair-launch networks only.
    pub training: u64,
    /// The same, for training validators and security audits.
    pub audit: u64,
    pub payouts: payout::Payouts,
    /// Recovery keys that spending or payout keys named (recovery.rs).
    pub guards: OrdMap<Hash, Hash>,
    /// Locks a recovery key replaced, and the lock that replaced each one.
    pub replaced: OrdMap<Hash, Hash>,
    /// Wave seed of the parent block; verifiers prove they rebuilt its sine.
    parent_wave: Hash,
    /// OM-REHEARSAL: the search that ended with the parent block. This block
    /// carries the shares and verifier proofs found during it.
    closed: Option<ProofJob>,
}
/// What a share or verifier proof was mined against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProofJob {
    pub parent: Hash,
    pub height: u64,
    pub bits: u64,
    /// Wave seed of `parent`; EMPTY when it has none.
    pub wave: Hash,
}
/// Largest block: 32 shares, 32 verifier proofs and one payment or recovery record.
pub const MAX_BLOCK_BYTES: usize = 20_480;
impl State {
    pub fn new(net: Hash) -> Self {
        Self {
            net,
            next: 0,
            parent: net,
            issued: 0,
            coins: OrdMap::new(),
            held: 0,
            timestamp: if net == qtst() { 1797465600 } else { 0 },
            chainwork: 0,
            names: OrdMap::new(),
            lessons: OrdMap::new(),
            recent: {
                let mut r = vec![EMPTY; SINE_WINDOW];
                r[0] = net;
                r
            },
            first_time: 0,
            window: rewards::Window::default(),
            training: 0,
            audit: 0,
            payouts: Default::default(),
            guards: OrdMap::new(),
            replaced: OrdMap::new(),
            parent_wave: EMPTY,
            closed: None,
        }
    }
    fn magic(&self) -> [u8; 4] {
        if self.net == om_id() {
            OM_MAGIC
        } else if fair_network(self.net) {
            fair_net_magic(self.net)
        } else if self.net == mainnet_id() {
            MAINNET_MAGIC
        } else if self.net == qtst() {
            TESTNET_MAGIC
        } else {
            DEV_MAGIC
        }
    }
    pub fn bits(&self) -> R<u64> {
        if !phased(self.net) {
            return Ok(BITS);
        }
        if self.next < 2 {
            return Ok(start(self.net));
        }
        // Parent is self.next-1 intervals after the height-zero anchor.
        let elapsed = i64::try_from(
            self.timestamp
                .checked_sub(self.first_time)
                .ok_or("anchor time")?,
        )
        .map_err(|_| "time overflow")?;
        let height = i64::try_from(self.next - 2).map_err(|_| "height overflow")?;
        let target = paced_target(
            pace(self.net),
            U256::from_be_bytes(decode(start(self.net)).unwrap()),
            elapsed,
            height,
            U256::from_be_bytes(decode(BITS).unwrap()),
        );
        Ok(encode(
            target
                .max(U256::from_be_bytes(decode(FLOOR).unwrap()))
                .to_be_bytes(),
        ))
    }
    /// The search running now, on top of the current tip.
    pub fn open_job(&self) -> R<ProofJob> {
        Ok(ProofJob { parent: self.parent, height: self.next, bits: self.bits()?, wave: self.parent_wave })
    }
    /// The search whose proofs the next block may carry. On OM-REHEARSAL that
    /// is the one the tip just closed, so work done during a block's whole
    /// five minutes is paid by the block after it.
    pub fn proof_job(&self) -> R<Option<ProofJob>> {
        if fair_network(self.net) { Ok(self.closed) } else { self.open_job().map(Some) }
    }
    fn window_ok(&self, t: &Payment) -> R<()> {
        let short = &self.recent[..SPEND_WINDOW];
        if t.sine {
            if !sine_network(self.net) {
                return Err("network does not accept SINEd payments");
            }
            return match t.anchor {
                Some(a) if a != EMPTY && t.input != EMPTY && self.recent.contains(&a) => Ok(()),
                _ => Err("expired or wrong SINE anchor"),
            };
        }
        if (t.input == EMPTY || t.input == lesson_input()) && t.anchor.is_some() {
            return match t.anchor {
                Some(a) if a != EMPTY && short.contains(&a) => Ok(()),
                _ => Err("expired or wrong spend anchor"),
            };
        }
        match (phased(self.net), t.anchor) {
            (true, Some(a)) if a != EMPTY && short.contains(&a) => Ok(()),
            (false, None) => Ok(()),
            _ => Err("expired or wrong spend anchor"),
        }
    }
    fn available(&self, t: &Payment) -> R<Option<(String, Hash)>> {
        self.window_ok(t)?;
        if let Some((part, serial)) = t.approval()? {
            self.check_approval(t, part, serial)?;
            return Ok(None);
        }
        if let Some(named) = t.guard_record()? {
            self.check_guard(t, named)?;
            return Ok(None);
        }
        if let Some(pack) = t.lesson_record()? {
            if !lessons_enabled(self.net) {
                return Err("lesson records are off on this network");
            }
            check(ML, &t.key, &t.message(&self.net), &t.sig)?;
            let signer = lock(ML, &t.key)?;
            if !self.names.values().any(|owner| *owner == signer) {
                return Err("register a name before recording lessons");
            }
            if self.lessons.contains_key(&pack) {
                return Err("lesson pack already recorded");
            }
            return Ok(None);
        }
        let reg = t.registration()?;
        if reg.is_some() {
            check(ML, &t.key, &t.message(&self.net), &t.sig)?;
        }
        if let Some((name, id)) = &reg {
            if self.names.contains_key(name) {
                return Err("name already registered");
            }
            if self.names.values().any(|owner| owner == id) {
                return Err("wallet already registered");
            }
        }
        Ok(reg)
    }
    fn check_spacing(&self, time: u64) -> R<()> {
        if phased(self.net) && self.next > 0 && time.saturating_sub(self.timestamp) < 300 {
            return Err("network requires 300 seconds between rewards");
        }
        Ok(())
    }
    /// A charter chain's first block can't be earlier than its charter says.
    fn check_start(&self, time: u64) -> R<()> {
        if self.next == 0 && genesis_network(self.net) {
            let charter = genesis::active().ok_or("no charter loaded")?;
            if time < charter.not_before {
                return Err("genesis is earlier than its charter allows");
            }
        }
        Ok(())
    }
    pub fn template(&self, miner: Hash, tx: Option<Payment>, timestamp: u64) -> R<Block> {
        self.template_with(miner, tx, None, timestamp)
    }
    /// A template that carries a recovery record instead of a payment.
    pub fn template_recovery(&self, miner: Hash, r: recovery::Recovery, timestamp: u64) -> R<Block> {
        self.template_with(miner, None, Some(r), timestamp)
    }
    fn template_with(&self, miner: Hash, tx: Option<Payment>, recovery: Option<recovery::Recovery>, timestamp: u64) -> R<Block> {
        if let Some(t) = &tx {
            self.available(t)?;
        }
        if let Some(r) = &recovery {
            self.check_recovery(r)?;
        }
        if monetary_network(self.net) && self.next == 0 && recovery.is_some() {
            return Err("genesis transaction");
        }
        self.check_spacing(timestamp)?;
        if monetary_network(self.net) && self.next == 0 && tx.is_some() {
            return Err("genesis transaction");
        }
        self.check_start(timestamp)?;
        let payout = self
            .subsidy()
            .checked_add(tx.as_ref().map_or(0, |t| t.fee))
            .ok_or("fee overflow")?;
        let mut b = Block {
            shares: Vec::new(),
            verifiers: Vec::new(),
            tone: shared::NO_TONE,
            salt: EMPTY,
            miner,
            tx,
            recovery,
            payout,
            h: TapeAHeader {
                magic: self.magic(),
                protocol_version: 2,
                active_suite_flags: ML,
                height: self.next,
                timestamp,
                prev_block_id: self.parent,
                tx_merkle_root: EMPTY,
                compact_target_u64: self.bits()?,
                nonce: 0,
            },
        };
        b.h.tx_merkle_root = b.root(&self.net);
        Ok(b)
    }
    fn credit(&mut self, id: Hash, owner: Hash, value: u64, unlock: u64) -> R<()> {
        if owner == EMPTY
            || value == 0
            || self
                .coins
                .insert(
                    id,
                    Coin {
                        owner,
                        value,
                        unlock,
                    },
                )
                .is_some()
        {
            return Err("invalid output");
        }
        self.held = self.held.checked_add(value).ok_or("supply conservation")?;
        Ok(())
    }
    fn subsidy(&self) -> u64 {
        if monetary_network(self.net) {
            mainnet::block_subsidy_atoms(self.next)
        } else {
            block_subsidy_atoms(self.next)
        }
    }
    fn transition(&self, b: &Block) -> R<Self> {
        let next = self.replay(b)?;
        // The root covers the first half of the tape, so this renders it. Last,
        // because it is the slow part.
        if b.h.tx_merkle_root != b.root(&self.net) {
            return Err("header or Merkle mismatch");
        }
        Ok(next)
    }
    /// Apply a block this node has already verified in full: every ledger rule,
    /// but not the proof of work or the tape again. The caller must know these
    /// are the exact bytes `verify` accepted. For anything else use `verify`.
    pub fn replay(&self, b: &Block) -> R<Self> {
        let h = &b.h;
        if b.tx.is_some() && b.recovery.is_some() {
            return Err("a block carries one payment or one recovery record");
        }
        if h.timestamp > MAX_TIMESTAMP {
            return Err("timestamp out of range");
        }
        if self.next == 0 && phased(self.net) && h.timestamp < GENESIS_FLOOR {
            return Err("genesis is older than this network allows");
        }
        self.check_spacing(h.timestamp)?;
        let fees = b.tx.as_ref().map_or(0, |t| t.fee);
        let subsidy = self.subsidy();
        if (!monetary_network(self.net) && !validate_outputs(self.next, fees, &[b.payout]))
            || subsidy.checked_add(fees) != Some(b.payout)
        {
            return Err("coinbase mismatch");
        }
        if h.height != self.next
            || h.prev_block_id != self.parent
            || h.magic != self.magic()
            || h.protocol_version != 2
            || h.active_suite_flags != ML
            || h.timestamp < self.timestamp
            || h.compact_target_u64 != self.bits()?
        {
            return Err("header or Merkle mismatch");
        }
        self.check_start(h.timestamp)?;
        let mut next = self.clone();
        if let Some(r) = &b.recovery {
            self.check_recovery(r)?;
            next.apply_recovery(r);
        }
        if let Some(t) = &b.tx {
            if let Some(named) = t.guard_record()? {
                self.window_ok(t)?;
                let signer = self.check_guard(t, named)?;
                next.guards.insert(signer, named);
            } else if let Some((part, serial)) = t.approval()? {
                self.window_ok(t)?;
                let signer = self.check_approval(t, part, serial)?;
                next.record_approval(t, part, signer)?;
            } else if let Some(pack) = t.lesson_record()? {
                self.available(t)?;
                let signer = lock(ML, &t.key)?;
                next.lessons.insert(pack, Lesson { signer, height: self.next });
            } else if let Some((name, id)) = self.available(t)? {
                check(ML, &t.key, &t.message(&self.net), &t.sig)?;
                next.names.insert(name, id);
            } else {
                let coin = next
                    .coins
                    .remove(&t.input)
                    .ok_or("missing or spent input")?;
                next.held = next.held.checked_sub(coin.value).ok_or("supply conservation")?;
                if self.next < coin.unlock {
                    return Err("immature");
                }
                // After a recovery, the new key holds the old key's coins.
                let holder = self.holder(coin.owner);
                if lock(ML, &t.key)? != holder {
                    return Err("owner mismatch");
                }
                let change = t
                    .amount
                    .checked_add(t.fee)
                    .and_then(|v| coin.value.checked_sub(v))
                    .ok_or("overspend")?;
                check(ML, &t.key, &t.message(&self.net), &t.sig)?;
                let id = t.id(&self.net);
                next.credit(id, t.recipient, t.amount, 0)?;
                if change > 0 {
                    next.credit(hash(&[b"QDEV_CHANGE", &id]), holder, change, 0)?
                }
            }
        }
        if shared_network(self.net) {
            let owners: Vec<_> = b.shares().iter().map(|s| s.owner).collect();
            let verifiers: Vec<_> = b.verifiers().iter().map(|v| v.owner).collect();
            let weight = work(h.compact_target_u64).ok_or("target")?;
            let proof_bits = self.proof_job()?.map_or(h.compact_target_u64, |j| j.bits);
            let proof_weight = rewards::share_work(work(proof_bits).ok_or("target")?);
            let parts = if fair_network(self.net) {
                rewards::Parts::fair(subsidy, fees).ok_or("fee overflow")?
            } else {
                rewards::Parts::legacy(b.payout)
            };
            next.training = next.training.checked_add(parts.training).ok_or("supply")?;
            next.audit = next.audit.checked_add(parts.audit).ok_or("supply")?;
            let outputs = next.window.advance_with(
                b.miner, weight, proof_weight, &owners, &verifiers, parts,
            )?;
            let unlock = self.next.checked_add(mainnet::COINBASE_MATURITY).ok_or("height overflow")?;
            for (owner, value) in outputs {
                next.credit(b.reward_id(owner), owner, value, unlock)?;
            }
        } else if b.payout > 0 {
            next.credit(
                b.coinbase(&self.net),
                b.miner,
                b.payout,
                self.next
                    .checked_add(if monetary_network(self.net) {
                        mainnet::COINBASE_MATURITY
                    } else {
                        COINBASE_MATURITY
                    })
                    .ok_or("height overflow")?,
            )?
        }
        next.issued = if monetary_network(self.net) {
            if self.next == 0 && b.tx.is_some() {
                return Err("genesis transaction");
            }
            mainnet::issued_after_coinbase(self.next, fees, b.payout, self.issued)
        } else {
            self.issued
                .checked_add(subsidy)
                .filter(|v| *v <= MAX_SUPPLY_ATOMS)
        }
        .ok_or("supply")?;
        // Coins people hold, plus what the chain holds for training and audits.
        if [next.training, next.audit].into_iter().try_fold(next.held, u64::checked_add) != Some(next.issued) {
            return Err("supply conservation");
        }
        next.closed = fair_network(self.net).then_some(self.open_job()?);
        next.parent = h.block_id();
        next.parent_wave = b.wave_seed();
        next.chainwork = self
            .chainwork
            .checked_add(work(h.compact_target_u64).ok_or("target")?)
            .ok_or("work overflow")?;
        if self.next == 0 {
            next.first_time = h.timestamp;
        }
        next.recent.rotate_right(1);
        next.recent[0] = next.parent;
        next.next = self.next.checked_add(1).ok_or("height overflow")?;
        next.timestamp = h.timestamp;
        Ok(next)
    }
    pub fn verify(&self, b: &Block, worker: &mut Worker) -> R<Self> {
        // Only a pinned, reviewed genesis opens mainnet. Never auto-select the first peer's.
        if self.net == mainnet_id() && self.next == 0 {
            match MAINNET_GENESIS {
                None => return Err("no QOIN mainnet genesis is pinned yet"),
                Some(pinned) if hex::encode(b.bytes()) != pinned => return Err("wrong QOIN mainnet genesis"),
                Some(_) => {}
            }
        }
        if monetary_network(self.net) && b.salt == EMPTY {
            return Err("unsealed QOIN challenge");
        }
        if self.net == qtst() && b.salt == EMPTY {
            return Err("unsealed QTST challenge");
        }
        let next = self.transition(b)?;
        if !worker.valid(&b.h, &self.net)? {
            return Err("invalid RandomX proof");
        }
        self.check_shares(b, worker)?;
        shared::check_tone(self.net, b.tone)?;
        self.check_verifiers(b, worker)?;
        Ok(next)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spends() {
        let a = qoin_crypto::create(ML).unwrap();
        let owner = lock(ML, &public(ML, &a).unwrap()).unwrap();
        let mut s = State::new([2; 32]);
        let b = s.template(owner, None, 1).unwrap();
        let id = b.coinbase(&s.net);
        let mut bad = b.clone();
        bad.payout += 1;
        bad.h.tx_merkle_root = bad.root(&s.net);
        assert_eq!(s.transition(&bad), Err("coinbase mismatch"));
        s = s.transition(&b).unwrap();
        let p = Payment::issue(&s.net, &a, id, [3; 32], 133700000, 1).unwrap();
        for _ in 1..60 {
            let b = s.template(owner, Some(p.clone()), 1).unwrap();
            assert_eq!(s.transition(&b), Err("immature"));
            s = s.transition(&s.template(owner, None, 1).unwrap()).unwrap();
        }
        let mut forged = p.clone();
        forged.amount += 1;
        assert!(s
            .transition(&s.template(owner, Some(forged), 2).unwrap())
            .is_err());
        let other = Payment::issue(&[4; 32], &a, id, [3; 32], 1, 1).unwrap();
        assert!(s
            .transition(&s.template(owner, Some(other), 2).unwrap())
            .is_err());
        let b = s.template(owner, Some(p.clone()), 2).unwrap();
        let raw = b.bytes();
        for n in 0..raw.len() {
            if n != 144 {
                assert!(Block::parse(&raw[..n]).is_err())
            }
        }
        s = s.transition(&Block::parse(&raw).unwrap()).unwrap();
        assert_eq!(
            s.transition(&s.template(owner, Some(p), 2).unwrap()),
            Err("missing or spent input")
        );
    }
}

#[cfg(test)]
mod timestamp_tests {
    use super::*;
    // Mine a block at `time` on top of `s`, header checks only.
    fn at(s: &State, time: u64) -> R<State> {
        s.transition(&s.template([1; 32], None, time)?)
    }
    #[test]
    fn no_backdating_on_phased_networks() {
        let g = at(&State::new(qtst()), GENESIS_FLOOR).unwrap();
        let b1 = at(&g, g.timestamp + 300).unwrap();
        // Earlier than its parent, equal to it, or under 300 s after it: refused.
        for early in [b1.timestamp - 1, b1.timestamp, b1.timestamp + 299] {
            assert!(b1
                .transition(&{
                    let mut b = b1.template([1; 32], None, b1.timestamp + 300).unwrap();
                    b.h.timestamp = early;
                    b.h.tx_merkle_root = b.root(&b1.net);
                    b
                })
                .is_err());
        }
        assert!(at(&b1, b1.timestamp + 300).is_ok());
    }
    #[test]
    fn genesis_cannot_be_backdated() {
        for net in [qtst(), rehearsal_id(), om_id(), mainnet_id()] {
            assert!(phased(net));
            let s = State::new(net);
            let mut b = s.template([1; 32], None, GENESIS_FLOOR).unwrap();
            for old in [0, 1, GENESIS_FLOOR - 1] {
                b.h.timestamp = old;
                assert!(s.transition(&b).is_err(), "net {net:?} took genesis at {old}");
            }
        }
        // The rehearsal genesis that already runs on test phones is after the floor.
        let s = State::new(rehearsal_id());
        assert_eq!(
            s.transition(&s.template([1; 32], None, GENESIS_FLOOR - 1).unwrap()),
            Err("genesis is older than this network allows")
        );
        assert!(at(&s, 1_798_254_655).is_ok());
        // Fixed-difficulty dev networks keep their old rule.
        assert!(at(&State::new([2; 32]), 1).is_ok());
    }
    #[test]
    fn timestamps_stay_in_range() {
        let dev = State::new([2; 32]);
        assert_eq!(at(&dev, MAX_TIMESTAMP + 1).err(), Some("timestamp out of range"));
        assert_eq!(at(&dev, u64::MAX).err(), Some("timestamp out of range"));
        let last = at(&dev, MAX_TIMESTAMP).unwrap();
        assert!(at(&last, MAX_TIMESTAMP).is_ok());
        // A phased chain at the very last allowed second still computes its difficulty.
        let g = at(&State::new(qtst()), GENESIS_FLOOR).unwrap();
        let far = at(&g, MAX_TIMESTAMP).unwrap();
        assert!(far.bits().is_ok());
        assert_eq!(at(&far, MAX_TIMESTAMP + 300).err(), Some("timestamp out of range"));
    }
    #[test]
    fn clock_limits() {
        assert_eq!(max_future_drift(qtst()), 0);
        assert_eq!(max_future_drift(rehearsal_id()), 0);
        assert_eq!(max_future_drift([2; 32]), 120);
        let now = 1_800_000_000;
        assert!(check_clock(now, now, 0).is_ok());
        assert_eq!(check_clock(now + 1, now, 0), Err("future timestamp"));
        assert!(check_clock(now + 120, now, 120).is_ok());
        assert_eq!(check_clock(now + 121, now, 120), Err("future timestamp"));
        // A clock at the top of u64 cannot wrap around and refuse everything.
        assert!(check_clock(u64::MAX, u64::MAX, 120).is_ok());
    }
}

#[cfg(test)]
mod qtst_tests {
    use super::*;
    #[test]
    fn rolling_window() {
        let sk = qoin_crypto::create(ML).unwrap();
        let owner = lock(ML, &public(ML, &sk).unwrap()).unwrap();
        let mut s = State::new(qtst());
        let mine = |s: &State| {
            s.transition(&s.template(owner, None, s.timestamp + 300).unwrap())
                .unwrap()
        };
        let input = s
            .template(owner, None, s.timestamp + 300)
            .unwrap()
            .coinbase(&s.net);
        for _ in 0..60 {
            s = mine(&s)
        }
        let p = Payment::window(s.parent, &sk, input, [3; 32], 123, 1).unwrap();
        let candidate = |s: &State, p: Payment| {
            let mut b = s.template(owner, None, s.timestamp + 300).unwrap();
            b.payout += p.fee;
            b.tx = Some(p);
            b.h.tx_merkle_root = b.root(&s.net);
            s.transition(&b)
        };
        let mut changed = p.clone();
        changed.anchor = Some(s.recent[1]);
        assert_eq!(candidate(&s, changed), Err("invalid signature"));
        let mut orphan = p.clone();
        orphan.anchor = Some([55; 32]);
        assert_eq!(candidate(&s, orphan), Err("expired or wrong spend anchor"));
        let old = Payment::issue(&[8; 32], &sk, input, [3; 32], 123, 1).unwrap();
        assert!(candidate(&s, old).is_err());
        for _ in 0..3 {
            assert!(candidate(&s, p.clone()).is_ok());
            s = mine(&s);
        }
        assert_eq!(candidate(&s, p), Err("expired or wrong spend anchor"));
    }
    #[test]
    fn sine_window() {
        let sk = qoin_crypto::create(ML).unwrap();
        let owner = lock(ML, &public(ML, &sk).unwrap()).unwrap();
        let mut s = State::new(qtst());
        let mine = |s: &State| {
            s.transition(&s.template(owner, None, s.timestamp + 300).unwrap())
                .unwrap()
        };
        let input = s
            .template(owner, None, s.timestamp + 300)
            .unwrap()
            .coinbase(&s.net);
        for _ in 0..60 {
            s = mine(&s)
        }
        let candidate = |s: &State, p: Payment| {
            let mut b = s.template(owner, None, s.timestamp + 300).unwrap();
            b.payout += p.fee;
            b.tx = Some(p);
            b.h.tx_merkle_root = b.root(&s.net);
            s.transition(&b)
        };
        let anchor = s.parent;
        let sine = Payment::sine(&s.net, anchor, &sk, input, [3; 32], 123, 1).unwrap();
        let normal = Payment::window(anchor, &sk, input, [3; 32], 123, 1).unwrap();
        // Wire round trip keeps the SINE mark, and the two kinds never share an id.
        let raw = sine.bytes();
        assert_eq!(raw.len(), 7334);
        let back = Payment::parse(&raw).unwrap();
        assert!(back.sine);
        assert_eq!(back.id(&s.net), sine.id(&s.net));
        assert_ne!(sine.id(&s.net), normal.id(&s.net));
        // A lesson record can never carry the SINE mark or its 24-hour window.
        let mut lesson_sine = sine.clone();
        lesson_sine.input = lesson_input();
        assert_eq!(
            Payment::parse(&lesson_sine.bytes()).err(),
            Some("lesson records cannot be SINEd")
        );
        // Flipping the kind breaks the signature in both directions.
        let mut as_normal = sine.clone();
        as_normal.sine = false;
        assert_eq!(candidate(&s, as_normal), Err("invalid signature"));
        let mut as_sine = normal.clone();
        as_sine.sine = true;
        assert_eq!(candidate(&s, as_sine), Err("invalid signature"));
        // Mainnet and the OM anchor refuse to sign or accept SINEs.
        assert!(Payment::sine(&mainnet_id(), anchor, &sk, input, [3; 32], 1, 1).is_err());
        assert!(Payment::sine(&om_id(), anchor, &sk, input, [3; 32], 1, 1).is_err());
        assert!(Payment::sine(&rehearsal_id(), anchor, &sk, input, [3; 32], 1, 1).is_ok());
        // After the 3-block spend window the normal payment is dead, the SINE is not.
        for _ in 0..SPEND_WINDOW {
            s = mine(&s);
        }
        assert_eq!(candidate(&s, normal), Err("expired or wrong spend anchor"));
        assert!(candidate(&s, sine.clone()).is_ok());
        // Still good on the last block of the SINE window, gone one block later.
        while s.recent[SINE_WINDOW - 1] != anchor {
            s = mine(&s);
        }
        assert!(candidate(&s, sine.clone()).is_ok());
        s = mine(&s);
        assert_eq!(
            candidate(&s, sine.clone()),
            Err("expired or wrong SINE anchor")
        );
        // A SINE with a fresh anchor spends the coin, and only once.
        let again = Payment::sine(&s.net, s.parent, &sk, input, [3; 32], 123, 1).unwrap();
        s = s
            .transition(&{
                let mut b = s.template(owner, None, s.timestamp + 300).unwrap();
                b.payout += again.fee;
                b.tx = Some(again.clone());
                b.h.tx_merkle_root = b.root(&s.net);
                b
            })
            .unwrap();
        assert_eq!(candidate(&s, again), Err("missing or spent input"));
    }
    #[test]
    fn waveform_is_not_mint_authority() {
        let s = State::new(qtst());
        let mut b = s.template([1; 32], None, s.timestamp + 300).unwrap();
        let mut worker = qoin_pow::Worker::default();
        assert_eq!(s.verify(&b, &mut worker), Err("unsealed QTST challenge"));

        // Even the exact canonical Part A digest and a valid seal cannot
        // authorize issuance without proof of work.
        let digest = qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false);
        b.seal([7; 32], digest);
        let invalid_nonce = (0..128u64)
            .find(|nonce| {
                b.h.nonce = *nonce;
                !worker.valid(&b.h, &s.net).unwrap()
            })
            .expect("find a nonce that fails the target");
        b.h.nonce = invalid_nonce;
        assert_eq!(s.verify(&b, &mut worker), Err("invalid RandomX proof"));
        assert_eq!(s.issued, 0);
        assert!(s.coins.is_empty());
    }

    #[test]
    fn difficulty_rules() {
        let mut s = State::new(qtst());
        let t = s.timestamp;
        for ts in [t, t + 300] {
            let b = s.template([1; 32], None, ts).unwrap();
            s = s.transition(&b).unwrap();
        }
        assert_eq!(s.bits(), Ok(START));
        s.timestamp += 172800;
        assert_eq!(s.bits(), Ok(0x203ffffe));
        let mut b = s.template([1; 32], None, s.timestamp + 300).unwrap();
        b.h.compact_target_u64 = BITS;
        assert!(s.transition(&b).is_err());
        b.h.compact_target_u64 = s.bits().unwrap();
        b.h.magic = DEV_MAGIC;
        assert!(s.transition(&b).is_err());
        assert_eq!(work(FLOOR), Some(4294967295));
        for invalid in [0, 0x20000100, 0x1f800001, BITS + 1, FLOOR - 1, u64::MAX] {
            assert_eq!(work(invalid), None);
        }
    }
}

#[test]
fn registry_is_signed_and_follows_chain_state() {
    for bad in [
        "Foo.qoin.me",
        "-hi.qoin.me",
        "a-.qoin.me",
        "x.y.qoin.me",
        "xn--a.qoin.me",
        "é.qoin.me",
        ".qoin.me",
        "a\0.qoin.me",
        "name.qoin.me ",
    ] {
        assert!(name_code(bad).is_err());
    }
    let sk = qoin_crypto::create(ML).unwrap();
    let s = State::new(qtst());
    let t = Payment::register(s.parent, &sk, "test.qoin.me").unwrap();
    let block = |p| s.template([5; 32], Some(p), s.timestamp).unwrap();
    let mut changed = t.clone();
    changed.recipient = name_code("other.qoin.me").unwrap();
    assert_eq!(
        s.template([5; 32], Some(changed), s.timestamp).unwrap_err(),
        "invalid signature"
    );
    let mut exploit = t.clone();
    exploit.fee = 1;
    assert!(s.template([5; 32], Some(exploit), s.timestamp).is_err());
    let next = s.transition(&block(t.clone())).unwrap();
    assert!(s.names.is_empty());
    assert_eq!(next.names["test.qoin.me"], lock(ML, &t.key).unwrap());
    assert_eq!(next.coins.len(), 1);
    assert_eq!(next.issued, block_subsidy_atoms(0));
    let second = Payment::register(next.parent, &sk, "alias.qoin.me").unwrap();
    assert!(next
        .template([5; 32], Some(second), next.timestamp)
        .is_err());
    assert!(State::new([2; 32])
        .template([5; 32], Some(t), s.timestamp)
        .is_err());
}

/// Optional device witness. Never an issuance authority or proof of humanity.
pub mod resonance {
    use qoin_crypto::{check, public, sign, ML};
    use qoin_primitives::{
        hash,
        q_lut::Q_LUT,
        tape_b::{phase_increment_48k, synth_sample_i16, SAMPLE_RATE, SOLFEGGIO_HZ},
        Hash,
    };

    pub const OFFSETS_NHZ: [u64; 4] =
        [4_000_000_000, 7_830_000_000, 10_100_000_000, 11_110_000_000];
    pub const WITNESS_SECONDS: u32 = 4;
    pub const TUNERS_HZ: [u64; 4] = [432, 528, 777, 888];
    pub const STAGES: usize = 3;
    pub const NOISE_PEAK: i32 = 2048;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ResonanceState {
        pub carrier_nhz: u64,
        pub offset_nhz: u64,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Voice {
        pub id: Hash,
        pub states: [ResonanceState; STAGES],
        pub tuner_nhz: u64,
    }

    #[derive(Debug, Clone)]
    pub struct Receipt {
        pub public_key: Vec<u8>,
        pub pcm_digest: Hash,
        pub signature: Vec<u8>,
    }

    pub fn voice(network: &Hash, pk: &[u8]) -> Result<Voice, &'static str> {
        if pk.len() != 2592 {
            return Err("invalid witness public key length");
        }
        let id = hash(&[b"QOIN_WITNESS_ID_V1", network, pk]);
        let profile = hash(&[b"QOIN_WITNESS_PROFILE_V2", &id]);
        let states = std::array::from_fn(|i| {
            let n = u16::from_le_bytes([profile[2 * i], profile[2 * i + 1]]);
            let slot = usize::from(n) % 36;
            ResonanceState {
                carrier_nhz: SOLFEGGIO_HZ[slot / 4] * 1_000_000_000,
                offset_nhz: OFFSETS_NHZ[slot % 4],
            }
        });
        Ok(Voice {
            id,
            states,
            tuner_nhz: TUNERS_HZ[usize::from(profile[6]) % 4] * 1_000_000_000,
        })
    }

    /// Public deterministic audio PRNG; never use it for cryptographic keys.
    struct FrostNoise {
        rng: u64,
        rows: [i32; 12],
        frame: u32,
        brown: i32,
    }

    impl FrostNoise {
        fn white(&mut self) -> i32 {
            self.rng = self.rng.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = self.rng;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^= z >> 31;
            i32::from((z >> 48) as i16)
        }

        fn new(seed: &Hash) -> Self {
            let mut noise = Self {
                rng: u64::from_le_bytes(seed[..8].try_into().unwrap()),
                rows: [0; 12],
                frame: 0,
                brown: 0,
            };
            for i in 0..noise.rows.len() {
                noise.rows[i] = noise.white();
            }
            noise
        }

        fn next(&mut self) -> i32 {
            self.frame += 1;
            // Octave-spaced sample-and-hold rows approximate pink noise.
            let row = self.frame.trailing_zeros() as usize;
            if row < self.rows.len() {
                self.rows[row] = self.white();
            }
            let pink = (self.rows.iter().sum::<i32>() + self.white()) / 4;
            // Bounded leaky integration approximates brown noise above
            // its low-frequency knee, without unbounded DC drift.
            let white = self.white();
            self.brown += (white - self.brown) / 64;
            ((pink + 4 * self.brown) / 16).clamp(-NOISE_PEAK, NOISE_PEAK)
        }
    }

    /// Separate witness PCM: does not alter canonical block audio or FrostSync.
    pub fn pcm(v: &Voice, block: &Hash, challenge: &Hash) -> Vec<u8> {
        let seed = hash(&[b"QOIN_WITNESS_PCM_V3", &v.id, block, challenge]);
        let mut l = u32::from_le_bytes(seed[..4].try_into().unwrap());
        let mut r = u32::from_le_bytes(seed[4..8].try_into().unwrap());
        let mut t = u32::from_le_bytes(seed[8..12].try_into().unwrap());
        let it = phase_increment_48k(v.tuner_nhz);
        let mut noise = FrostNoise::new(&hash(&[b"QOIN_FROSTNOISE_V1", &seed]));
        let frames = (WITNESS_SECONDS * SAMPLE_RATE) as usize;
        let mut bytes = Vec::with_capacity(frames * 4);
        for state in &v.states {
            let il = phase_increment_48k(state.carrier_nhz);
            let ir = phase_increment_48k(state.carrier_nhz + state.offset_nhz);
            for _ in 0..frames / STAGES {
                // Phase accumulators survive stage changes. The common-mode
                // tuner has one eighth gain, leaving ample PCM headroom.
                let tune = i32::from(synth_sample_i16(t, &Q_LUT));
                let texture = noise.next();
                for phase in [l, r] {
                    let primary = i32::from(synth_sample_i16(phase, &Q_LUT));
                    let sample = (((6 * primary + tune) >> 3) + texture) as i16;
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                l = l.wrapping_add(il);
                r = r.wrapping_add(ir);
                t = t.wrapping_add(it);
            }
        }
        bytes
    }

    fn message(network: &Hash, block: &Hash, challenge: &Hash, id: &Hash, digest: &Hash) -> Hash {
        hash(&[
            b"QOIN_WITNESS_RECEIPT_V3",
            network,
            block,
            challenge,
            id,
            digest,
        ])
    }

    /// Use an independent observer key, not a wallet spend key.
    pub fn attest(
        network: &Hash,
        block: &Hash,
        challenge: &Hash,
        observer_secret: &[u8],
    ) -> Result<Receipt, &'static str> {
        if *challenge == [0; 32] {
            return Err("missing witness challenge");
        }
        let public_key = public(ML, observer_secret)?;
        let v = voice(network, &public_key)?;
        let pcm_digest = hash(&[&pcm(&v, block, challenge)]);
        let signature = sign(
            ML,
            observer_secret,
            &message(network, block, challenge, &v.id, &pcm_digest),
        )?;
        Ok(Receipt {
            public_key,
            pcm_digest,
            signature,
        })
    }

    /// Caller must supply a fresh, outstanding challenge and an independently
    /// validated block, and consume the challenge after success.
    pub fn verify(
        network: &Hash,
        block: &Hash,
        challenge: &Hash,
        receipt: &Receipt,
    ) -> Result<Hash, &'static str> {
        if *challenge == [0; 32] {
            return Err("missing witness challenge");
        }
        let v = voice(network, &receipt.public_key)?;
        check(
            ML,
            &receipt.public_key,
            &message(network, block, challenge, &v.id, &receipt.pcm_digest),
            &receipt.signature,
        )?;
        if hash(&[&pcm(&v, block, challenge)]) != receipt.pcm_digest {
            return Err("witness PCM mismatch");
        }
        Ok(v.id)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn frostnoise_is_bounded_reproducible_and_seeded() {
            let mut a = FrostNoise::new(&[1; 32]);
            let mut b = FrostNoise::new(&[1; 32]);
            let mut c = FrostNoise::new(&[2; 32]);
            let mut distinct = false;
            let mut nonzero = false;
            for _ in 0..192_000 {
                let x = a.next();
                assert_eq!(x, b.next());
                assert!(x.abs() <= NOISE_PEAK);
                distinct |= x != c.next();
                nonzero |= x != 0;
            }
            assert!(distinct && nonzero);
        }

        #[test]
        fn signed_voice_is_bound_to_network_block_and_challenge() {
            let net = [1; 32];
            let block = [2; 32];
            let challenge = [3; 32];
            let sk = qoin_crypto::create(ML).unwrap();
            let receipt = attest(&net, &block, &challenge, &sk).unwrap();
            let v = voice(&net, &receipt.public_key).unwrap();
            let audio = pcm(&v, &block, &challenge);
            assert_eq!(audio.len(), 768_000);
            assert_eq!(audio, pcm(&v, &block, &challenge));
            assert!(TUNERS_HZ.contains(&(v.tuner_nhz / 1_000_000_000)));
            for state in v.states {
                assert!(SOLFEGGIO_HZ.contains(&(state.carrier_nhz / 1_000_000_000)));
                assert!(OFFSETS_NHZ.contains(&state.offset_nhz));
            }
            assert!(audio.chunks_exact(2).all(|s| {
                i32::from(i16::from_le_bytes([s[0], s[1]])).abs() <= 21_504 + NOISE_PEAK
            }));
            let mut retuned = v.clone();
            retuned.tuner_nhz = if v.tuner_nhz == 432_000_000_000 {
                528_000_000_000
            } else {
                432_000_000_000
            };
            assert_ne!(audio, pcm(&retuned, &block, &challenge));
            assert_eq!(verify(&net, &block, &challenge, &receipt), Ok(v.id));
            assert!(verify(&[9; 32], &block, &challenge, &receipt).is_err());
            assert!(verify(&net, &[9; 32], &challenge, &receipt).is_err());
            assert!(verify(&net, &block, &[9; 32], &receipt).is_err());
            assert!(attest(&net, &block, &[0; 32], &sk).is_err());
            let mut altered = receipt.clone();
            altered.pcm_digest[0] ^= 1;
            assert!(verify(&net, &block, &challenge, &altered).is_err());
            let other = qoin_crypto::create(ML).unwrap();
            let second = attest(&net, &block, &challenge, &other).unwrap();
            assert_ne!(v.id, verify(&net, &block, &challenge, &second).unwrap());
            assert_ne!(receipt.pcm_digest, second.pcm_digest);
        }
    }
}

#[test]
fn registry_non_qtst_network_binding() {
    let s = State::new([2; 32]);
    let sk = qoin_crypto::create(ML).unwrap();
    let t = Payment::register_network(&s.net, s.parent, &sk, "alice.qoin.me").unwrap();
    let b = s.template([5; 32], Some(t.clone()), 1).unwrap();
    let next = s.transition(&Block::parse(&b.bytes()).unwrap()).unwrap();
    assert_eq!(next.names["alice.qoin.me"], lock(ML, &t.key).unwrap());
    assert!(next.template([5; 32], Some(t), 2).is_err());
    let wrong = Payment::register_network(&[3; 32], s.parent, &sk, "bob.qoin.me").unwrap();
    assert!(s.template([5; 32], Some(wrong), 1).is_err());
}

#[test]
fn mainnet_has_no_genesis_yet() {
    let state = State::new(mainnet_id());
    assert_ne!(mainnet_id(), qoin_primitives::rc_id());
    assert_eq!(state.bits(), Ok(MAINNET_START));
    let mut worker = Worker::default();
    // The retired RC fixture and any freshly made block 0 are both refused.
    let raw = hex::decode(include_str!("../../../scripts/rc-genesis.hex").trim()).unwrap();
    assert!(state.verify(&Block::parse(&raw).unwrap(), &mut worker).is_err());
    let b = state.template([1; 32], None, GENESIS_FLOOR).unwrap();
    assert_eq!(b.h.compact_target_u64, MAINNET_START);
    assert_eq!(state.verify(&b, &mut worker).err(), Some("no QOIN mainnet genesis is pinned yet"));
}

#[test]
fn candidate_subsidy_and_maturity() {
    let mut state = State::new(mainnet_id());
    let mut b = state.template([1; 32], None, GENESIS_FLOOR).unwrap();
    assert_eq!(b.payout, 1_337_013_370);
    assert_eq!(b.h.magic, MAINNET_MAGIC);
    assert_eq!(state.issued, 0);
    let cb = b.coinbase(&state.net);
    assert_eq!(state.transition(&b).unwrap().coins[&cb].unlock, 60);
    for wrong in [0, 1_337_013_369, 1_337_013_371, 1_337_082_420] {
        b.payout = wrong;
        b.h.tx_merkle_root = b.root(&state.net);
        assert_eq!(state.transition(&b), Err("coinbase mismatch"));
    }
    state.next = mainnet::TERMINAL_HEIGHT;
    assert_eq!(
        state.template([1; 32], None, 300).unwrap().payout,
        mainnet::TERMINAL_DUST_ATOMS
    );
    state.next += 1;
    assert_eq!(state.template([1; 32], None, 300).unwrap().payout, 0);
}

#[test]
fn om_starts_empty_and_rejects_rehearsal() {
    let state = State::new(om_id());
    assert_ne!(state.net, mainnet_id());
    assert_eq!((state.next, state.issued, state.chainwork), (0, 0, 0));
    assert!(state.coins.is_empty() && state.names.is_empty());
    let raw = hex::decode(include_str!("../../../scripts/rc-genesis.hex").trim()).unwrap();
    let rc = Block::parse(&raw).unwrap();
    assert!(state.verify(&rc, &mut Worker::default()).is_err());
    let b = state.template([1;32], None, 1798761600).unwrap();
    assert_eq!(b.h.prev_block_id, om_id());
    assert_eq!(b.wave_network(), om_id());
    assert_eq!(b.payout, 1_337_013_370);
    assert_eq!(Block::parse(&b.bytes()).unwrap().bytes(), b.bytes());
    assert!(state.verify(&b, &mut Worker::default()).is_err());
}

#[cfg(test)]
mod genesis_tests {
    use super::*;
    use crate::invite::{admits, fork_id, Invite};
    use qoin_primitives::tape_b::{derive_params, WaveHalf};

    fn seal(b: &mut Block, worker: &mut Worker) {
        b.seal([3; 32], WaveHalf::full(b.wave_seed(), false));
        while !worker.valid(&b.h, &b.wave_network()).unwrap() {
            b.h.nonce += 1;
        }
    }
    // One test, because a process loads one charter.
    #[test]
    fn charter_genesis_and_invites() {
        let keys: Vec<_> = (0..3).map(|_| qoin_crypto::create(ML).unwrap()).collect();
        let id = |sk: &Secret| lock(ML, &public(ML, sk).unwrap()).unwrap();
        let mut locks: Vec<_> = keys.iter().map(id).collect();
        locks.sort_unstable();
        let start = 1_798_761_600u64;
        let mut text = format!("{}\nname=unit\ntone=528\nnot-before={start}\ndedication={}\nimprint={}\ninvite-threshold=2\n", genesis::FIRST_LINE, qoin_primitives::imprint::LOVE_ALWAYS, "07".repeat(32));
        for k in &locks {
            text += &format!("invite-key={}\n", hex::encode(k));
        }
        let mut payers: Vec<_> = (0..3).map(|_| qoin_crypto::create(ML).unwrap()).collect();
        payers.sort_by_key(|sk| id(sk));
        for sk in &payers {
            text += &format!("payout-key={}\n", hex::encode(id(sk)));
        }
        let charter = genesis::activate(text.as_bytes()).unwrap();
        assert!(genesis::activate(text.replace("528", "639").as_bytes()).is_err());
        let net = charter.network;
        assert!(fair_network(net) && phased(net) && sine_network(net) && net != rehearsal_id());

        let mut worker = Worker::default();
        let s0 = State::new(net);
        let template = |time: u64| {
            let mut b = s0.template([1; 32], None, time).unwrap();
            b.set_tone(4).unwrap();
            b
        };
        // Whatever the block holds, its tape plays the charter's 528 Hz.
        for time in start..start + 20 {
            assert_eq!(derive_params(&template(time).wave_seed()).f_l_nhz, 528_000_000_000);
        }
        assert_ne!(template(start).wave_seed(), template(start + 1).wave_seed());
        assert_eq!(s0.template([1; 32], None, start - 1).err(), Some("genesis is earlier than its charter allows"));
        let mut b0 = template(start);
        seal(&mut b0, &mut worker);
        let b0 = Block::parse(&b0.bytes()).unwrap();
        assert_eq!((b0.h.magic, b0.h.prev_block_id), (GENESIS_MAGIC, net));
        let s1 = s0.verify(&b0, &mut worker).unwrap();
        assert_eq!(s1.issued, 1_337_013_370);
        assert_eq!((s1.training, s1.audit), (133_701_337, 66_850_668));
        assert!(s0.replay(&b0).unwrap() == s1);
        // Fully mined, but too early or sealed over another tone: refused.
        let mut early = template(start);
        early.h.timestamp = start - 1;
        seal(&mut early, &mut worker);
        assert_eq!(s0.verify(&early, &mut worker).err(), Some("genesis is earlier than its charter allows"));
        let mut off = template(start);
        let mut seed = off.wave_seed();
        qoin_primitives::tape_b::name_tone(&mut seed, 639);
        off.seal([3; 32], WaveHalf::full(seed, false));
        while !worker.valid(&off.h, &net).unwrap() {
            off.h.nonce += 1;
        }
        assert_eq!(s0.verify(&off, &mut worker).err(), Some("header or Merkle mismatch"));
        // No other network takes it, and later blocks keep to the nine.
        for other in [rehearsal_id(), om_id(), mainnet_id()] {
            assert!(State::new(other).verify(&b0, &mut worker).is_err());
        }
        // Difficulty here rises when blocks come at the 300-second minimum, holds
        // at 330 and falls behind that. On the older networks it never rises.
        let after = |net: Hash, blocks: u64, gap: u64| {
            let mut s = s1.clone();
            s.net = net;
            s.next = blocks + 1;
            s.timestamp = s.first_time + blocks * gap;
            work(s.bits().unwrap()).unwrap()
        };
        let start = work(START).unwrap();
        assert_eq!(after(charter.network, 120, 330), start);
        assert_eq!(after(charter.network, 120, 300), 2 * start);
        assert_eq!(after(charter.network, 1200, 300), 1024 * start);
        assert_eq!(after(charter.network, 100_000, 300), work(FLOOR).unwrap());
        assert!(after(charter.network, 120, 345) < start);
        for net in [rehearsal_id(), om_id(), qtst()] {
            assert_eq!(after(net, 1200, 300), start);
        }
        // Mainnet steers the same way from a much higher start.
        let high = work(MAINNET_START).unwrap();
        assert_eq!(high, 262_143);
        assert_eq!(after(mainnet_id(), 0, 330), high);
        assert_eq!(after(mainnet_id(), 120, 330), high);
        assert_eq!(after(mainnet_id(), 120, 300), 2 * high + 1);
        assert!(after(mainnet_id(), 120, 345) < high);
        let mut b1 = s1.template([1; 32], None, b0.h.timestamp + 300).unwrap();
        b1.set_tone(4).unwrap();
        let later = derive_params(&b1.wave_seed()).f_l_nhz / 1_000_000_000;
        assert!(SOLFEGGIO.contains(&(later as u16)));
        seal(&mut b1, &mut worker);
        s1.verify(&b1, &mut worker).unwrap();

        // Invites: a tone alone opens nothing, two of the three named keys do.
        let fork = fork_id(charter, 2, &b1.h.block_id());
        assert_ne!(fork, net);
        let mut invite = Invite::generate(&fork, [1; 32], 6, 100).unwrap();
        assert_eq!(derive_params(&invite.seed(&fork)).f_l_nhz, 741_000_000_000);
        assert_eq!(invite.verify(charter, &fork, 2), Err("not enough invite signatures"));
        invite.add_signature(&fork, &keys[0]).unwrap();
        assert!(invite.add_signature(&fork, &keys[0]).is_err());
        assert_eq!(invite.verify(charter, &fork, 2), Err("not enough invite signatures"));
        let mut fake = invite.clone();
        fake.add_signature(&fork, &qoin_crypto::create(ML).unwrap()).unwrap();
        assert_eq!(fake.verify(charter, &fork, 2), Err("signature from a key the genesis did not name"));
        let mut twice = invite.clone();
        twice.signatures.push(twice.signatures[0].clone());
        assert!(twice.verify(charter, &fork, 2).is_err());
        invite.add_signature(&fork, &keys[2]).unwrap();
        let invite = Invite::parse(&invite.bytes()).unwrap();
        invite.verify(charter, &fork, 99).unwrap();
        assert!(invite.verify(charter, &fork, 100).is_err());
        assert!(invite.verify(charter, &fork_id(charter, 3, &b1.h.block_id()), 2).is_err());
        for change in [|i: &mut Invite| i.member = [2; 32], |i: &mut Invite| i.serial += 1, |i: &mut Invite| i.expires += 1] {
            let mut moved = invite.clone();
            change(&mut moved);
            assert!(moved.verify(charter, &fork, 2).is_err());
        }
        assert!(Invite::generate(&fork, [1; 32], 9, 100).is_err());
        let members = [invite.member].into();
        assert!(admits(&members, &b1).is_ok());
        let mut stranger = b1.clone();
        stranger.miner = [9; 32];
        assert_eq!(admits(&members, &stranger), Err("not invited"));
        payouts_need_two_of_the_three(&s1, &payers, &keys[0], &mut worker);
    }
    /// Continues the charter chain above from its genesis.
    fn payouts_need_two_of_the_three(s1: &State, payers: &[Secret], outsider: &Secret, worker: &mut Worker) {
        use payout::{Part, APPROVAL_BLOCKS};
        let net = s1.net;
        let to = [8; 32];
        let block = |s: &State, tx: Option<Payment>| -> R<Block> {
            let mut b = s.template([1; 32], tx, s.timestamp + 300)?;
            b.set_tone(4)?;
            Ok(b)
        };
        // Unmined blocks are enough for the rules; one full path is mined below.
        let step = |s: &State, tx: Payment| s.transition(&block(s, Some(tx))?);
        let yes = |s: &State, n: usize, part, to, amount| {
            Payment::approve(&net, s.parent, &payers[n], part, s.payouts.serial(part), to, amount).unwrap()
        };
        let t = Part::Training;
        let amount = 100_000_000;

        // Refused: outsiders, too much, SINEd or paying a fee, a forged amount, another chain.
        let bad = Payment::approve(&net, s1.parent, outsider, t, 0, to, amount).unwrap();
        assert_eq!(step(s1, bad).err(), Some("not one of the payout keys the genesis named"));
        assert_eq!(step(s1, yes(s1, 0, t, to, s1.training + 1)).err(), Some("payout is more than the chain holds for it"));
        assert!(Payment::approve(&net, s1.parent, &payers[0], t, 0, to, 0).is_err());
        let good = yes(s1, 0, t, to, amount);
        assert_eq!(Payment::parse(&good.bytes()).unwrap().bytes(), good.bytes());
        for change in [|p: &mut Payment| p.sine = true, |p: &mut Payment| p.fee = 1, |p: &mut Payment| p.input[23] = 2, |p: &mut Payment| p.anchor = None] {
            let mut p = good.clone();
            change(&mut p);
            assert!(Payment::parse(&p.bytes()).is_err());
            assert!(step(s1, p).is_err());
        }
        for change in [|p: &mut Payment| p.amount += 1, |p: &mut Payment| p.recipient = [9; 32], |p: &mut Payment| p.input[23] = 1] {
            let mut p = good.clone();
            change(&mut p);
            if p.input[23] == 1 { p.amount = 1; }
            assert_eq!(step(s1, p).err(), Some("invalid signature"));
        }
        let foreign = Payment::approve(&rehearsal_id(), s1.parent, &payers[0], t, 0, to, amount).unwrap();
        assert_eq!(step(s1, foreign).err(), Some("invalid signature"));
        for other in [rehearsal_id(), om_id(), qtst()] {
            let s = State::new(other);
            let p = Payment::approve(&other, s.parent, &payers[0], t, 0, to, 1).unwrap();
            assert!(s.available(&p).is_err());
        }

        // One approval pays nothing, and one key can't approve twice.
        let a = step(s1, good.clone()).unwrap();
        assert_eq!(step(&a, yes(&a, 0, t, to, amount)).err(), Some("this key already approved this payout"));
        assert!(a.payouts.paid.is_empty() && a.coins.values().all(|c| c.owner != to));
        assert_eq!(a.training, 2 * 133_701_337);
        // Other amounts, addresses or parts don't add up with it.
        for p in [yes(&a, 1, t, to, amount - 1), yes(&a, 1, t, [9; 32], amount), yes(&a, 1, Part::Audit, to, amount)] {
            assert!(step(&a, p).unwrap().payouts.paid.is_empty());
        }
        // Changing one's mind takes the first approval back.
        let moved = step(&a, yes(&a, 0, t, [9; 32], amount)).unwrap();
        assert!(step(&moved, yes(&moved, 1, t, to, amount)).unwrap().payouts.paid.is_empty());

        // The second pays, once, mined and checked in full.
        let second = yes(&a, 2, t, to, amount);
        let mut mined = block(&a, Some(second.clone())).unwrap();
        seal(&mut mined, worker);
        let c = a.verify(&Block::parse(&mined.bytes()).unwrap(), worker).unwrap();
        let coin = &c.coins[&second.id(&net)];
        assert_eq!((coin.owner, coin.value, coin.unlock), (to, amount, a.next + 60));
        assert_eq!((c.training, c.audit), (3 * 133_701_337 - amount, 3 * 66_850_668));
        assert_eq!(c.issued, 3 * 1_337_013_370);
        assert_eq!((c.payouts.serial(t), c.payouts.serial(Part::Audit), c.payouts.standing(c.next).count()), (1, 0, 0));
        // A still-anchored approval from that payout can't start another.
        let again = yes(&a, 1, t, to, amount);
        assert!(c.window_ok(&again).is_ok());
        assert_eq!(step(&c, again).err(), Some("approval is for another payout"));

        // Approvals lapse.
        let b = step(&a, yes(&a, 1, t, [9; 32], amount)).unwrap();
        let mut late = b.clone();
        late.next = s1.next + APPROVAL_BLOCKS;
        assert_eq!(late.payouts.standing(late.next).count(), 2);
        assert_eq!(late.payouts.standing(late.next + 1).count(), 1);
        a_reward_sheet_pays_line_by_line(&c, payers, outsider);
        a_recovered_payout_key_passes_its_role(&c, payers);
    }
    /// A payout key that named a recovery key can be replaced. The old key's
    /// approvals stop counting and the new key takes its place in the 2 of 3.
    fn a_recovered_payout_key_passes_its_role(c: &State, payers: &[Secret]) {
        use payout::Part;
        use recovery::{Recovery, SLH192};
        let net = c.net;
        let t = Part::Training;
        let (to, amount) = ([0x0c; 32], 1_000);
        let step = |s: &State, tx: Option<Payment>, r: Option<Recovery>| -> R<State> {
            let mut b = match r {
                Some(r) => s.template_recovery([1; 32], r, s.timestamp + 300)?,
                None => s.template([1; 32], tx, s.timestamp + 300)?,
            };
            b.set_tone(4)?;
            s.transition(&b)
        };
        let yes = |s: &State, sk: &Secret| Payment::approve(&net, s.parent, sk, t, s.payouts.serial(t), to, amount).unwrap();
        let id = |sk: &Secret| lock(ML, &public(ML, sk).unwrap()).unwrap();
        let rk = qoin_crypto::create(SLH192).unwrap();
        let named = lock(SLH192, &public(SLH192, &rk).unwrap()).unwrap();
        let fresh = qoin_crypto::create(ML).unwrap();
        let (old, new) = (id(&payers[1]), id(&fresh));
        // Key 1 approves, then names its recovery key and is replaced.
        let s = step(c, Some(yes(c, &payers[1])), None).unwrap();
        assert_eq!(s.payouts.standing(s.next).count(), 1);
        let s = step(&s, Some(Payment::guard(&net, s.parent, &payers[1], named).unwrap()), None).unwrap();
        let into_other = Recovery::sign(&net, s.parent, &rk, old, id(&payers[0])).unwrap();
        assert_eq!(step(&s, None, Some(into_other)).err(), Some("the new key already holds a payout role"));
        let s = step(&s, None, Some(Recovery::sign(&net, s.parent, &rk, old, new).unwrap())).unwrap();
        assert_eq!(s.payouts.standing(s.next).count(), 0, "the old key's approval stopped counting");
        assert_eq!(step(&s, Some(yes(&s, &payers[1])), None).err(), Some("this key was replaced by its recovery key"));
        // The new key and key 0 make two of three, and the payout goes through.
        let s = step(&s, Some(yes(&s, &fresh)), None).unwrap();
        assert!(s.payouts.paid.len() == c.payouts.paid.len());
        let s = step(&s, Some(yes(&s, &payers[0])), None).unwrap();
        assert_eq!(s.payouts.paid.last().map(|p| (p.recipient, p.amount)), Some((to, amount)));
    }
    /// Two Frozen AI runners on one sheet: each line needs two of the three,
    /// and a line nobody approved pays nobody.
    fn a_reward_sheet_pays_line_by_line(c: &State, payers: &[Secret], outsider: &Secret) {
        use payout::Part;
        use sheet::Sheet;
        let net = c.net;
        let t = Part::Training;
        let (ann, ben) = ([0x0a; 32], [0x0b; 32]);
        let sheet = Sheet { round: [0x5e; 32], part: t, start: c.payouts.serial(t), lines: vec![(ann, 60_000_000), (ben, 59_999_999)] };
        let sheet = Sheet::parse(&sheet.text()).unwrap();
        assert!(sheet.total().unwrap() <= c.training);
        let made = |s: &State| -> Vec<sheet::Made> {
            s.payouts.paid.iter().filter(|p| p.part == t).enumerate().map(|(n, p)| (n as u64, p.recipient, p.amount)).collect()
        };
        let step = |s: &State, sk: &Secret| -> R<State> {
            let (_, to, amount) = sheet.next(s.payouts.serial(t), &made(s))?.ok_or("sheet is paid")?;
            let tx = Payment::approve(&net, s.parent, sk, t, s.payouts.serial(t), to, amount)?;
            let mut b = s.template([1; 32], Some(tx), s.timestamp + 300)?;
            b.set_tone(4)?;
            s.transition(&b)
        };
        assert_eq!(step(c, outsider).err(), Some("not one of the payout keys the genesis named"));
        let mut s = c.clone();
        for (line, (to, amount)) in sheet.lines.iter().enumerate() {
            s = step(&s, &payers[0]).unwrap();
            assert!(s.coins.values().all(|coin| coin.owner != *to), "one approval paid line {line}");
            s = step(&s, &payers[2]).unwrap();
            let coin = s.coins.values().find(|coin| coin.owner == *to).unwrap();
            assert_eq!(coin.value, *amount);
        }
        assert_eq!(sheet.next(s.payouts.serial(t), &made(&s)).unwrap(), None);
        assert_eq!(c.training + 4 * 133_701_337 - s.training, sheet.total().unwrap());
    }
}

#[test]
fn lesson_records_need_a_name_and_stay_off_monetary_networks() {
    let sk = qoin_crypto::create(ML).unwrap();
    let s = State::new(qtst());
    let pack = [7u8; 32];
    // A wallet with no name cannot record.
    let early = Payment::lesson(&s.net, s.parent, &sk, pack).unwrap();
    assert_eq!(
        s.template([5; 32], Some(early), s.timestamp).unwrap_err(),
        "register a name before recording lessons"
    );
    let reg = Payment::register(s.parent, &sk, "jake.qoin.me").unwrap();
    let named = s
        .transition(&s.template([5; 32], Some(reg), s.timestamp).unwrap())
        .unwrap();
    let t = Payment::lesson(&named.net, named.parent, &sk, pack).unwrap();
    assert_eq!(Payment::parse(&t.bytes()).unwrap().bytes(), t.bytes());
    // Tampering with the pack id or adding value breaks the record.
    let mut moved = t.clone();
    moved.recipient = [8; 32];
    assert_eq!(
        named.template([5; 32], Some(moved), named.timestamp + 300).unwrap_err(),
        "invalid signature"
    );
    let mut paid = t.clone();
    paid.amount = 1;
    assert_eq!(
        named.template([5; 32], Some(paid), named.timestamp + 300).unwrap_err(),
        "invalid lesson record"
    );
    let b = named.template([5; 32], Some(t.clone()), named.timestamp + 300).unwrap();
    let after = named.transition(&Block::parse(&b.bytes()).unwrap()).unwrap();
    assert_eq!(
        after.lessons[&pack],
        Lesson { signer: lock(ML, &t.key).unwrap(), height: named.next }
    );
    assert_eq!(after.issued, named.issued + block_subsidy_atoms(named.next));
    // The same pack cannot be recorded twice.
    let again = Payment::lesson(&after.net, after.parent, &sk, pack).unwrap();
    assert_eq!(
        after.template([5; 32], Some(again), after.timestamp + 300).unwrap_err(),
        "lesson pack already recorded"
    );
    // QOIN, OM and the rehearsal refuse lesson records.
    for net in [mainnet_id(), om_id(), rehearsal_id()] {
        assert!(Payment::lesson(&net, [1; 32], &sk, pack).is_err());
        let mut forged = t.clone();
        forged.anchor = Some(net);
        assert_eq!(
            State::new(net).available(&forged).unwrap_err(),
            "lesson records are off on this network"
        );
    }
}
