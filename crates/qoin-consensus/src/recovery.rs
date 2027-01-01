//! Key recovery.
//!
//! A spending or payout key (its lock) may name one recovery key, once, in a
//! guard record that the key itself signs. The recovery key is an
//! SLH-DSA-SHAKE-192s key, a hash-based suite with no lattice assumption, made
//! offline and kept apart from the spending key. If the spending key is stolen
//! or its algorithm breaks, a recovery record signed by the recovery key
//! replaces the old lock with a new one. From then on the old key can't spend
//! or approve payouts, and its coins, its change and its payout-key role belong
//! to the new lock.
//!
//! What it can't do: undo a spend the thief already made. Name the recovery key
//! before the spending key holds anything. Whoever holds the recovery key has
//! the last word over that lock, so keep it offline. A guard can't be changed
//! or removed, so a stolen spending key can't swap it.
use super::*;
pub use qoin_crypto::SLH192;

/// Input marker of a guard record. No coin id can equal it.
pub fn guard_input() -> Hash {
    hash(&[b"QOIN/GUARD/1".as_slice()])
}
/// Guard and recovery records need a block anchor: every phased network.
pub fn recovery_network(net: Hash) -> bool {
    phased(net)
}
pub const KEY_BYTES: usize = 48;
pub const SIG_BYTES: usize = 16_224;
/// Suite, anchor, old lock, new lock, public key, signature.
pub const BYTES: usize = 2 + 32 * 3 + KEY_BYTES + SIG_BYTES;

/// A recovery key's order to replace `old` with `new`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub anchor: Hash,
    pub old: Hash,
    pub new: Hash,
    pub key: Vec<u8>,
    pub sig: Vec<u8>,
}
impl Recovery {
    pub fn sign(net: &Hash, anchor: Hash, sk: &Secret, old: Hash, new: Hash) -> R<Self> {
        if *net == EMPTY || anchor == EMPTY || old == EMPTY || new == EMPTY || old == new {
            return Err("invalid recovery");
        }
        let mut r = Self { anchor, old, new, key: public(SLH192, sk)?, sig: vec![] };
        r.sig = sign(SLH192, sk, &r.message(net))?;
        Ok(r)
    }
    fn message(&self, net: &Hash) -> Vec<u8> {
        hash(&[b"QOIN_RECOVER_V1", &self.anchor, net, &SLH192.to_be_bytes(), &self.old, &self.new, &self.key]).to_vec()
    }
    pub fn bytes(&self) -> Vec<u8> {
        [&SLH192.to_be_bytes()[..], &self.anchor, &self.old, &self.new, &self.key, &self.sig].concat()
    }
    pub fn parse(mut b: &[u8]) -> R<Self> {
        if b.len() != BYTES || take::<2>(&mut b)? != SLH192.to_be_bytes() {
            return Err("recovery size or suite");
        }
        let r = Self {
            anchor: take(&mut b)?,
            old: take(&mut b)?,
            new: take(&mut b)?,
            key: take::<KEY_BYTES>(&mut b)?.to_vec(),
            sig: b.to_vec(),
        };
        if r.anchor == EMPTY || r.old == EMPTY || r.new == EMPTY || r.old == r.new {
            return Err("invalid recovery");
        }
        Ok(r)
    }
    pub fn id(&self, net: &Hash) -> Hash {
        hash(&[b"QOIN_RECOVERY_ID", net, &self.bytes()])
    }
    /// The lock of the recovery key that signed this.
    pub fn signer(&self) -> R<Hash> {
        lock(SLH192, &self.key)
    }
}
/// True when a block's record bytes start with the recovery suite.
pub(crate) fn is_recovery(b: &[u8]) -> bool {
    b.len() >= 2 && b[..2] == SLH192.to_be_bytes()
}

impl Payment {
    /// Names `recovery` (the lock of an SLH-DSA-SHAKE-192s key) as the
    /// recovery key of the signing key. Allowed once per key.
    pub fn guard(net: &Hash, anchor: Hash, sk: &Secret, recovery: Hash) -> R<Self> {
        if *net == EMPTY || anchor == EMPTY || recovery == EMPTY {
            return Err("invalid guard record");
        }
        Self::signed(net, sk, guard_input(), recovery, 0, 0, Some(anchor))
    }
    /// The recovery lock a guard record names, if it is one.
    pub fn guard_record(&self) -> R<Option<Hash>> {
        if self.input != guard_input() {
            return Ok(None);
        }
        if self.anchor.is_none() || self.sine || self.recipient == EMPTY || self.amount != 0 || self.fee != 0 {
            return Err("invalid guard record");
        }
        Ok(Some(self.recipient))
    }
}

impl State {
    /// The lock that now holds what `owner` held, after any recoveries.
    pub fn holder(&self, owner: Hash) -> Hash {
        let mut h = owner;
        // A lock can be replaced once, and never by a lock that was itself
        // replaced, so this chain has no loops.
        while let Some(next) = self.replaced.get(&h) {
            h = *next;
        }
        h
    }
    /// The recovery lock `owner` named, if any.
    pub fn guard_of(&self, owner: &Hash) -> Option<Hash> {
        self.guards.get(owner).copied()
    }
    pub(super) fn check_guard(&self, t: &Payment, recovery: Hash) -> R<Hash> {
        if !recovery_network(self.net) {
            return Err("recovery is off on this network");
        }
        let signer = lock(ML, &t.key)?;
        if self.replaced.contains_key(&signer) {
            return Err("this key was replaced by its recovery key");
        }
        if self.guards.contains_key(&signer) {
            return Err("this key already names a recovery key");
        }
        if recovery == signer {
            return Err("a key can't be its own recovery key");
        }
        check(ML, &t.key, &t.message(&self.net), &t.sig)?;
        Ok(signer)
    }
    pub(super) fn check_recovery(&self, r: &Recovery) -> R<()> {
        if !recovery_network(self.net) {
            return Err("recovery is off on this network");
        }
        if !self.recent[..SPEND_WINDOW].contains(&r.anchor) {
            return Err("expired or wrong recovery anchor");
        }
        let named = self.guards.get(&r.old).ok_or("this key names no recovery key")?;
        if r.signer()? != *named {
            return Err("not the recovery key this key named");
        }
        if self.replaced.contains_key(&r.old) {
            return Err("this key was already replaced");
        }
        if self.replaced.contains_key(&r.new) {
            return Err("the new key was itself replaced");
        }
        // Two payout roles in one key would let it count twice toward 2 of 3.
        if let Some(c) = genesis::active().filter(|c| c.network == self.net) {
            if c.payout_keys.iter().any(|k| self.holder(*k) == r.new) {
                return Err("the new key already holds a payout role");
            }
        }
        check(SLH192, &r.key, &r.message(&self.net), &r.sig)
    }
    pub(super) fn apply_recovery(&mut self, r: &Recovery) {
        self.replaced.insert(r.old, r.new);
        // The old key's standing payout approvals stop counting.
        self.payouts.forget(&r.old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(sk: &Secret) -> Hash {
        lock(ML, &public(ML, sk).unwrap()).unwrap()
    }
    fn next(s: &State, tx: Option<Payment>) -> State {
        let b = s.template([5; 32], tx, s.timestamp + 300).unwrap();
        s.transition(&Block::parse(&b.bytes()).unwrap()).unwrap()
    }
    #[test]
    fn a_recovery_key_replaces_a_stolen_spending_key() {
        let (sk, fresh, thief_rk) = (qoin_crypto::create(ML).unwrap(), qoin_crypto::create(ML).unwrap(), qoin_crypto::create(SLH192).unwrap());
        let rk = qoin_crypto::create(SLH192).unwrap();
        let (old, new) = (id(&sk), id(&fresh));
        let named = lock(SLH192, &public(SLH192, &rk).unwrap()).unwrap();
        // Block 0 pays `old`; 60 more blocks let the coin mature.
        let s0 = State::new(qtst());
        let b0 = s0.template(old, None, GENESIS_FLOOR).unwrap();
        let coin = b0.coinbase(&s0.net);
        let mut s = s0.transition(&b0).unwrap();
        for _ in 0..60 {
            s = next(&s, None);
        }
        // Nothing to recover before a guard names a recovery key.
        let early = Recovery::sign(&s.net, s.parent, &rk, old, new).unwrap();
        assert_eq!(s.template_recovery([5; 32], early, s.timestamp + 300).err(), Some("this key names no recovery key"));

        // The guard: once, signed by the key, never by anyone else's key.
        let guard = Payment::guard(&s.net, s.parent, &sk, named).unwrap();
        assert_eq!(Payment::parse(&guard.bytes()).unwrap().bytes(), guard.bytes());
        let mut forged = guard.clone();
        forged.recipient = [9; 32];
        assert_eq!(s.template([5; 32], Some(forged), s.timestamp + 300).err(), Some("invalid signature"));
        let s = next(&s, Some(guard));
        assert_eq!(s.guard_of(&old), Some(named));
        let swap = Payment::guard(&s.net, s.parent, &sk, [9; 32]).unwrap();
        assert_eq!(s.template([5; 32], Some(swap), s.timestamp + 300).err(), Some("this key already names a recovery key"));

        // Refused: another recovery key, a tampered order, an old anchor.
        let wrong = Recovery::sign(&s.net, s.parent, &thief_rk, old, [7; 32]).unwrap();
        assert_eq!(s.template_recovery([5; 32], wrong, s.timestamp + 300).err(), Some("not the recovery key this key named"));
        let mut moved = Recovery::sign(&s.net, s.parent, &rk, old, new).unwrap();
        moved.new = [7; 32];
        assert_eq!(s.template_recovery([5; 32], moved, s.timestamp + 300).err(), Some("invalid signature"));
        let stale = Recovery::sign(&s.net, [3; 32], &rk, old, new).unwrap();
        assert_eq!(s.template_recovery([5; 32], stale, s.timestamp + 300).err(), Some("expired or wrong recovery anchor"));
        assert!(Recovery::sign(&s.net, s.parent, &rk, old, old).is_err());

        // The recovery itself, through the block format.
        let r = Recovery::sign(&s.net, s.parent, &rk, old, new).unwrap();
        assert_eq!(Recovery::parse(&r.bytes()).unwrap(), r);
        let b = s.template_recovery([5; 32], r.clone(), s.timestamp + 300).unwrap();
        assert!(b.bytes().len() <= MAX_BLOCK_BYTES);
        let parsed = Block::parse(&b.bytes()).unwrap();
        assert_eq!((parsed.recovery.as_ref(), parsed.tx.is_none()), (Some(&r), true));
        let s = s.transition(&parsed).unwrap();
        assert_eq!(s.holder(old), new);

        // A block can't carry both records.
        let mut both = s.template([5; 32], None, s.timestamp + 300).unwrap();
        both.recovery = Some(r.clone());
        both.tx = Some(Payment::guard(&s.net, s.parent, &fresh, named).unwrap());
        assert_eq!(s.transition(&both).err(), Some("a block carries one payment or one recovery record"));
        // Once only, and the old key can't spend or name a new guard.
        let again = Recovery::sign(&s.net, s.parent, &rk, old, [7; 32]).unwrap();
        assert_eq!(s.template_recovery([5; 32], again, s.timestamp + 300).err(), Some("this key was already replaced"));
        let thief = Payment::window(s.parent, &sk, coin, [6; 32], 100, 0).unwrap();
        let b = s.template([5; 32], Some(thief), s.timestamp + 300).unwrap();
        assert_eq!(s.transition(&b).err(), Some("owner mismatch"));
        let regard = Payment::guard(&s.net, s.parent, &sk, [9; 32]).unwrap();
        assert_eq!(s.template([5; 32], Some(regard), s.timestamp + 300).err(), Some("this key was replaced by its recovery key"));

        // The new key spends the old key's coin, and the change is its own.
        let spend = Payment::window(s.parent, &fresh, coin, [6; 32], 100, 0).unwrap();
        let after = next(&s, Some(spend.clone()));
        let change = &after.coins[&hash(&[b"QDEV_CHANGE", &spend.id(&after.net)])];
        assert_eq!(change.owner, new);
        assert_eq!(after.coins[&spend.id(&after.net)].owner, [6; 32]);
        // The new key can name its own recovery key.
        let s = next(&after, Some(Payment::guard(&after.net, after.parent, &fresh, named).unwrap()));
        assert_eq!(s.guard_of(&new), Some(named));
    }
    #[test]
    fn recovery_needs_an_anchored_network() {
        let rk = qoin_crypto::create(SLH192).unwrap();
        let dev = [0x44; 32];
        assert!(!recovery_network(dev));
        assert!([qtst(), mainnet_id(), om_id(), rehearsal_id()].into_iter().all(recovery_network));
        let s = State::new(dev);
        let r = Recovery::sign(&dev, [1; 32], &rk, [2; 32], [3; 32]).unwrap();
        assert_eq!(s.check_recovery(&r).err(), Some("recovery is off on this network"));
        let mut raw = r.bytes();
        raw.pop();
        assert!(Recovery::parse(&raw).is_err());
    }
}
