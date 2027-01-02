//! Rules of a practice round, and the checks anyone can repeat on the file.
//!
//! 1. VIRGO makes a number and shows only its fingerprint, naming a drand round
//!    that doesn't exist yet.
//! 2. The watchers sign the fingerprint. They need 72 of the 108 weight.
//! 3. The drand round comes out. VIRGO shows its number. If it won't, the round
//!    goes on with drand alone.
//! 4. Both numbers and each person's birth lock make that person's own tapes.
//! 5. The first valid RandomX attempt wins the whole fixed reward.
use crate::{
    hash,
    tape::{face, sign_of, Tape},
    R,
};
use fips204::{
    ml_dsa_87 as ml,
    traits::{KeyGen, SerDes, Signer, Verifier},
};
use qoin_pow::Engine;
use qoin_primitives::Hash;
use serde_json::{json, Value};
use zeroize::Zeroizing;

pub const NETWORK: &str = "FROSTWAVEZ/PRACTICE/1";
pub const SEATS: [u64; 6] = [4, 8, 15, 16, 23, 42];
pub const WEIGHT: u64 = 108;
pub const QUORUM: u64 = 72;
/// One full turn of the quorum per block, on average.
const TRIES: u64 = WEIGHT;
pub const REWARD: u64 = 1_337_013_370;

const DRAND_START: u64 = 1_692_803_367;
pub const DRAND_EVERY: u64 = 3;
/// The newest drand quicknet round at a Unix time, and when a round comes out.
pub fn drand_at(unix: u64) -> u64 {
    unix.saturating_sub(DRAND_START) / DRAND_EVERY + 1
}
pub fn drand_time(round: u64) -> u64 {
    DRAND_START + round.saturating_sub(1) * DRAND_EVERY
}

fn keys(seed: &Hash) -> (ml::PublicKey, ml::PrivateKey) {
    ml::KG::keygen_from_seed(seed)
}
fn lock(pk: &[u8]) -> Hash {
    qoin_crypto::lock(qoin_crypto::ML, pk).expect("ML-DSA-87 key length")
}
fn sign(sk: &ml::PrivateKey, msg: &Hash) -> R<Vec<u8>> {
    Ok(sk.try_sign(msg, NETWORK.as_bytes())?.to_vec())
}
fn signed(pk: &[u8], msg: &Hash, sig: &[u8]) -> bool {
    let (Ok(pk), Ok(sig)) = (pk.try_into(), sig.try_into()) else { return false };
    ml::PublicKey::try_from_bytes(pk).is_ok_and(|k| k.verify(msg, sig, NETWORK.as_bytes()))
}

/// A practice device. Everything secret comes from its one number.
pub struct Device {
    pub seat: u64,
    secret: Zeroizing<Hash>,
    pub birth: Hash,
}
impl Device {
    pub fn new(seat: u64, secret: Hash) -> Self {
        let mut d = Self { seat, secret: Zeroizing::new(secret), birth: [0; 32] };
        d.birth = d.lock_after(None);
        d
    }
    /// The first key, or the key that a Tape A turned it into. The tape is
    /// public, so the device's secret is always mixed in.
    fn seed(&self, tape_a: Option<&Hash>) -> Zeroizing<Hash> {
        Zeroizing::new(match tape_a {
            None => hash(b"KEY-BIRTH", &[&self.secret[..]]),
            Some(t) => hash(b"KEY-ROTATE", &[&self.secret[..], t]),
        })
    }
    fn lock_after(&self, tape_a: Option<&Hash>) -> Hash {
        lock(&keys(&self.seed(tape_a)).0.into_bytes())
    }
    fn watcher(&self) -> (ml::PublicKey, ml::PrivateKey) {
        keys(&Zeroizing::new(hash(b"KEY-WATCH", &[&self.secret[..]])))
    }
}

/// What the file says about a device: public parts only.
pub struct Member {
    pub seat: u64,
    pub birth: Hash,
    watcher: Vec<u8>,
    lock: Hash,
    tape_a: Option<Hash>,
    pub coins: u64,
}
pub struct State {
    pub members: Vec<Member>,
    pub height: u64,
    tip: Hash,
}

pub fn first_line(devices: &[Device]) -> Value {
    let list: Vec<Value> = devices
        .iter()
        .map(|d| json!({"seat": d.seat, "birth": hex::encode(d.birth), "watcher": hex::encode(d.watcher().0.into_bytes())}))
        .collect();
    json!({"network": NETWORK, "value": "none", "devices": list})
}
impl State {
    pub fn open(v: &Value) -> R<Self> {
        if v["network"] != NETWORK {
            return Err("not a Frostwavez practice file".into());
        }
        let mut members = Vec::new();
        let mut tip = hash(b"FIRST", &[]);
        for d in v["devices"].as_array().ok_or("devices")? {
            let (seat, birth, watcher) = (num(d, "seat")?, h32(d, "birth")?, bytes(d, "watcher")?);
            tip = hash(b"FIRST", &[&tip, &seat.to_le_bytes(), &birth, &hash(b"WATCHER", &[&watcher])]);
            members.push(Member { seat, birth, watcher, lock: birth, tape_a: None, coins: 0 });
        }
        if members.iter().map(|m| m.seat).ne(SEATS) {
            return Err("the seats must be 4 8 15 16 23 42".into());
        }
        Ok(Self { members, height: 0, tip })
    }
}

fn bytes(v: &Value, k: &str) -> R<Vec<u8>> {
    Ok(hex::decode(v[k].as_str().ok_or_else(|| format!("missing {k}"))?)?)
}
fn h32(v: &Value, k: &str) -> R<Hash> {
    bytes(v, k)?.try_into().map_err(|_| format!("bad {k}").into())
}
fn num(v: &Value, k: &str) -> R<u64> {
    v[k].as_u64().ok_or_else(|| format!("missing {k}").into())
}

/// VIRGO's sealed number, signed by the watchers before the drand round exists.
pub struct Sealed {
    virgo: Zeroizing<Hash>,
    fingerprint: Hash,
    pub drand_round: u64,
    signatures: Vec<Vec<u8>>,
}
fn watched(s: &State, fingerprint: &Hash, round: u64) -> Hash {
    hash(b"WATCH", &[&s.tip, &s.height.to_le_bytes(), fingerprint, &round.to_le_bytes()])
}
fn fingerprint(s: &State, virgo: &Hash) -> Hash {
    hash(b"VIRGO", &[&s.tip, virgo])
}
pub fn seal(s: &State, devices: &[Device], virgo: Hash, now: u64) -> R<Sealed> {
    // Two rounds ahead: the watchers must finish signing before it exists.
    let drand_round = drand_at(now) + 2;
    let fingerprint = fingerprint(s, &virgo);
    let msg = watched(s, &fingerprint, drand_round);
    let signatures = devices.iter().map(|d| sign(&d.watcher().1, &msg)).collect::<R<_>>()?;
    Ok(Sealed { virgo: Zeroizing::new(virgo), fingerprint, drand_round, signatures })
}

/// drand's number is the SHA-256 of its signature.
pub fn drand_number(signature: &[u8]) -> Hash {
    use sha2::{Digest, Sha256};
    Sha256::digest(signature).into()
}
fn core(s: &State, fingerprint: &Hash, round: u64, drand: &Hash, virgo: Option<&Hash>) -> Hash {
    let shown: &[u8] = virgo.map_or(&[], |v| &v[..]);
    let n = [u8::from(virgo.is_some())];
    hash(b"ROUND", &[&s.tip, &s.height.to_le_bytes(), fingerprint, &round.to_le_bytes(), drand, &n, shown])
}
fn tape(s: &State, core: &Hash, m: &Member) -> Tape {
    let own = hash(b"TAPE", &[core, &m.birth]);
    Tape::new(core, &own, face(s.height), sign_of(&m.birth), m.seat)
}
fn attempt(core: &Hash, birth: &Hash, next: &Hash, nonce: u64) -> Hash {
    hash(b"ATTEMPT", &[core, birth, next, &nonce.to_le_bytes()])
}
pub fn engine() -> R<Engine> {
    Ok(Engine::new(&hash(b"RANDOMX", &[]), false)?)
}
fn wins(pow: &Hash) -> bool {
    u64::from_be_bytes(pow[..8].try_into().unwrap()) < u64::MAX / TRIES
}
fn block_id(core: &Hash, birth: &Hash, next: &Hash, nonce: u64, pow: &Hash) -> Hash {
    hash(b"BLOCK", &[core, birth, next, &nonce.to_le_bytes(), pow])
}
/// Whose turn each of the 108 tries is, spread evenly by weight.
pub fn turns() -> Vec<usize> {
    let mut owed = [0i64; SEATS.len()];
    (0..WEIGHT)
        .map(|_| {
            for (o, w) in owed.iter_mut().zip(SEATS) {
                *o += w as i64;
            }
            let i = (0..SEATS.len()).max_by_key(|&i| (owed[i], i)).unwrap();
            owed[i] -= WEIGHT as i64;
            i
        })
        .collect()
}

/// Race the six seats and return the finished round as one line of the file.
pub fn race(s: &State, devices: &[Device], sealed: &Sealed, drand_sig: &[u8], reveal: bool, rx: &mut Engine) -> R<(Value, u64)> {
    let virgo = reveal.then_some(&*sealed.virgo);
    let core = core(s, &sealed.fingerprint, sealed.drand_round, &drand_number(drand_sig), virgo);
    let mut runners = Vec::new();
    for (m, d) in s.members.iter().zip(devices) {
        if d.birth != m.birth {
            return Err("these device secrets belong to another practice file".into());
        }
        let mut t = tape(s, &core, m);
        let a = t.side_a();
        runners.push((t, a, d.lock_after(Some(&a)), 0u64));
    }
    let order = turns();
    let mut tries = 0;
    loop {
        let i = order[(tries % WEIGHT) as usize];
        let (t, a, next, nonce) = &mut runners[i];
        let (m, d) = (&s.members[i], &devices[i]);
        tries += 1;
        let pow = rx.calculate(&t.both(&attempt(&core, &m.birth, next, *nonce)));
        if !wins(&pow) {
            *nonce += 1;
            continue;
        }
        let (pk, sk) = keys(&d.seed(m.tape_a.as_ref()));
        let id = block_id(&core, &m.birth, next, *nonce, &pow);
        let line = json!({
            "height": s.height,
            "fingerprint": hex::encode(sealed.fingerprint),
            "drand_round": sealed.drand_round,
            "watchers": sealed.signatures.iter().map(hex::encode).collect::<Vec<_>>(),
            "drand": hex::encode(drand_sig),
            "virgo": virgo.map(hex::encode),
            "winner": hex::encode(m.birth),
            "tape_a": hex::encode(*a),
            "next_lock": hex::encode(*next),
            "nonce": *nonce,
            "pow": hex::encode(pow),
            "key": hex::encode(pk.into_bytes()),
            "signature": hex::encode(sign(&sk, &id)?),
            "id": hex::encode(id),
        });
        return Ok((line, tries));
    }
}

pub struct Accepted {
    pub member: usize,
    pub next: Hash,
    pub tape: Tape,
}
/// Check one line in full and add it. Nothing changes unless every check passes.
pub fn accept(s: &mut State, v: &Value, rx: &mut Engine) -> R<Accepted> {
    if num(v, "height")? != s.height {
        return Err("wrong height".into());
    }
    let (fp, round) = (h32(v, "fingerprint")?, num(v, "drand_round")?);
    let msg = watched(s, &fp, round);
    let sigs = v["watchers"].as_array().ok_or("missing watchers")?;
    if sigs.len() != s.members.len() {
        return Err("one watcher slot per seat".into());
    }
    let weight: u64 = s
        .members
        .iter()
        .zip(sigs)
        .filter(|(m, sig)| {
            sig.as_str().and_then(|x| hex::decode(x).ok()).is_some_and(|x| signed(&m.watcher, &msg, &x))
        })
        .map(|(m, _)| m.seat)
        .sum();
    if weight < QUORUM {
        return Err(format!("only {weight} of {WEIGHT} watched, {QUORUM} needed").into());
    }
    let virgo = if v["virgo"].is_null() { None } else { Some(h32(v, "virgo")?) };
    if virgo.is_some_and(|n| fingerprint(s, &n) != fp) {
        return Err("VIRGO's number doesn't match its fingerprint".into());
    }
    let core = core(s, &fp, round, &drand_number(&bytes(v, "drand")?), virgo.as_ref());
    let birth = h32(v, "winner")?;
    let i = s.members.iter().position(|m| m.birth == birth).ok_or("unknown device")?;
    let (next, nonce, pow, key) = (h32(v, "next_lock")?, num(v, "nonce")?, h32(v, "pow")?, bytes(v, "key")?);
    let mut t = tape(s, &core, &s.members[i]);
    let side_a = h32(v, "tape_a")?;
    if t.side_a() != side_a {
        return Err("wrong Tape A".into());
    }
    if rx.calculate(&t.both(&attempt(&core, &birth, &next, nonce))) != pow || !wins(&pow) {
        return Err("bad RandomX work".into());
    }
    if key.len() != ml::PK_LEN || lock(&key) != s.members[i].lock {
        return Err("not the key this device last announced".into());
    }
    let id = block_id(&core, &birth, &next, nonce, &pow);
    if h32(v, "id")? != id || !signed(&key, &id, &bytes(v, "signature")?) {
        return Err("bad signature".into());
    }
    let m = &mut s.members[i];
    m.lock = next;
    m.tape_a = Some(side_a);
    m.coins += REWARD;
    s.tip = id;
    s.height += 1;
    Ok(Accepted { member: i, next, tape: t })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn devices() -> Vec<Device> {
        SEATS.iter().map(|&w| Device::new(w, [w as u8; 32])).collect()
    }
    fn round(s: &State, d: &[Device], n: u8, reveal: bool, rx: &mut Engine) -> Value {
        let sealed = seal(s, d, [n; 32], 1_800_000_000).unwrap();
        race(s, d, &sealed, &[n; 48], reveal, rx).unwrap().0
    }
    #[test]
    fn seats_take_their_weight_in_turns() {
        let t = turns();
        assert_eq!(SEATS.iter().sum::<u64>(), WEIGHT);
        for (i, w) in SEATS.iter().enumerate() {
            assert_eq!(t.iter().filter(|&&x| x == i).count() as u64, *w);
        }
        assert!(t[..20].contains(&5) && t[..20].contains(&2), "no seat goes all at once");
    }
    #[test]
    fn the_named_drand_round_is_in_the_future() {
        for now in 1_800_000_000..1_800_000_004 {
            let (s, d) = (State::open(&first_line(&devices())).unwrap(), devices());
            let r = seal(&s, &d, [1; 32], now).unwrap().drand_round;
            assert!(drand_time(r) > now + DRAND_EVERY && drand_time(drand_at(now)) <= now);
        }
        // Checked against the live network: round 35362252 was the newest at 11:42:00 UTC on Jan 2 2027.
        assert_eq!(drand_at(1_798_890_120), 35_362_252);
    }
    #[test]
    fn rounds_chain_rotate_keys_and_refuse_changes() {
        let (d, mut rx) = (devices(), engine().unwrap());
        let first = first_line(&d);
        let mut s = State::open(&first).unwrap();
        let mut lines = Vec::new();
        // Keep going until one device has won twice, so a rotated key is used.
        while lines.len() < 2 || s.members.iter().all(|m| m.coins < 2 * REWARD) {
            let n = lines.len() as u8;
            let line = round(&s, &d, n, n != 1, &mut rx); // VIRGO stays silent in round 1
            let before = s.members.iter().map(|m| m.lock).collect::<Vec<_>>();
            let a = accept(&mut s, &line, &mut rx).unwrap();
            assert_ne!(before[a.member], s.members[a.member].lock);
            lines.push(line);
        }
        assert!(lines[1]["virgo"].is_null());
        assert_eq!(s.members.iter().map(|m| m.coins).sum::<u64>(), REWARD * lines.len() as u64);
        // The whole file checks again from nothing.
        let mut again = State::open(&first).unwrap();
        for l in &lines {
            accept(&mut again, l, &mut rx).unwrap();
        }
        assert_eq!(again.tip, s.tip);

        let good = &lines[0];
        let mut refuse = |change: &dyn Fn(&mut Value), why: &str| {
            let mut bad = good.clone();
            change(&mut bad);
            let mut s = State::open(&first).unwrap();
            let e = accept(&mut s, &bad, &mut rx).err().expect(why).to_string();
            assert!(e.contains(why), "{e} is not {why}");
            assert_eq!(s.height, 0);
        };
        let zero = hex::encode([0; 32]);
        refuse(&|v| v["virgo"] = json!(hex::encode([0xee; 32])), "match its fingerprint");
        refuse(&|v| v["fingerprint"] = json!(zero), "0 of 108 watched");
        refuse(&|v| v["drand_round"] = json!(1), "0 of 108 watched");
        // Without 42 the rest have 66, which isn't enough. Without 23 and 8 they have 77.
        refuse(&|v| v["watchers"][5] = json!(""), "only 66 of 108 watched");
        refuse(&|v| v["drand"] = json!("00"), "wrong Tape A");
        refuse(&|v| v["virgo"] = Value::Null, "wrong Tape A");
        refuse(&|v| v["tape_a"] = json!(zero), "wrong Tape A");
        refuse(&|v| v["next_lock"] = json!(zero), "bad RandomX work");
        refuse(&|v| v["nonce"] = json!(v["nonce"].as_u64().unwrap() + 1), "bad RandomX work");
        refuse(&|v| v["key"] = lines[1]["watchers"][0].clone(), "last announced");
        refuse(&|v| v["signature"] = v["watchers"][0].clone(), "bad signature");
        refuse(&|v| v["winner"] = json!(zero), "unknown device");
        refuse(&|v| v["height"] = json!(1), "wrong height");
        let mut few = good.clone();
        few["watchers"][4] = json!("");
        few["watchers"][1] = json!("");
        accept(&mut State::open(&first).unwrap(), &few, &mut rx).unwrap();
    }
    #[test]
    fn a_key_needs_the_secret_and_the_tape() {
        let (a, b) = (Device::new(4, [1; 32]), Device::new(4, [2; 32]));
        let tape = [7; 32];
        assert_ne!(a.lock_after(Some(&tape)), b.lock_after(Some(&tape)));
        assert_ne!(a.lock_after(Some(&tape)), a.lock_after(Some(&[8; 32])));
        assert_eq!(a.lock_after(Some(&tape)), a.lock_after(Some(&tape)));
    }
}
