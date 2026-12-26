//! A wallet whose keys keep changing.
//!
//! Each lock's key comes from a chain secret that is replaced by its own hash
//! after every key, so the file never holds what is needed to rebuild spent
//! keys. Signing destroys the key and saves the file before the payment is
//! handed out: signing twice is impossible, not just discouraged.
//!
//! Something secret must still exist to prove ownership. Here it is the chain
//! secret, and the backup phrase is a copy of it. `heal` mixes in new
//! randomness, so a stolen file or old backup stops working for new coins.
use crate::{
    hash,
    ledger::{Body, LockInfo, Out, Tx, MAX_IO},
    ots,
    pool::{self, Note, Spent, View, MAX_SPEND, UNIT},
    random, seal, write_private, Hash, R,
};
use borsh::{BorshDeserialize, BorshSerialize};
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, Zeroizing};

/// Unused locks a restore looks through past the last used one.
pub const GAP: usize = 50;

#[derive(BorshSerialize, BorshDeserialize)]
struct Slot {
    lock: Hash,
    key: ots::Key,
}
#[derive(BorshSerialize, BorshDeserialize)]
struct Data {
    chain: [u8; 32],
    slots: Vec<Slot>,
    /// Signed payments the chain hasn't confirmed yet. Their keys are already gone.
    sent: Vec<Tx>,
    /// Signed payments handed only to an AI node. They stay here until the chain
    /// confirms them, so a refused job's payment can be offered again.
    held: Vec<Tx>,
    /// Names, addresses and so on that must never reach an AI node.
    private: Vec<String>,
    /// Like `chain`, for private notes.
    note_chain: [u8; 32],
    /// Seed and commitment of every private note asked for or made.
    notes: Vec<(Hash, Hash)>,
}
impl Drop for Data {
    fn drop(&mut self) {
        self.chain.zeroize();
        self.note_chain.zeroize();
        self.notes.iter_mut().for_each(|n| n.0.zeroize());
    }
}
pub struct Wallet {
    path: PathBuf,
    pass: Zeroizing<String>,
    data: Data,
    guard: PathBuf,
}
impl Drop for Wallet {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.guard);
    }
}

fn step(chain: &mut [u8; 32]) -> Slot {
    let key = ots::Key::from_seed(hash(&[b"FROZEN-OPUS/KEY/1", &chain[..]]));
    let next = hash(&[b"FROZEN-OPUS/CHAIN/1", &chain[..]]);
    chain.zeroize();
    *chain = next;
    Slot {
        lock: key.lock(),
        key,
    }
}

fn note_chain(chain: &[u8; 32]) -> [u8; 32] {
    hash(&[b"FROZEN-OPUS/NOTES/1", chain])
}
fn note_step(chain: &mut [u8; 32]) -> (Hash, Hash) {
    let seed = hash(&[b"FROZEN-OPUS/NOTE-SEED/1", &chain[..]]);
    *chain = hash(&[b"FROZEN-OPUS/NOTE-CHAIN/1", &chain[..]]);
    (seed, pool::commitment(&seed))
}

impl Wallet {
    fn claim(path: &Path) -> R<PathBuf> {
        let guard = path.with_extension("lock");
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&guard)
            .map_err(|_| {
                format!(
                    "this wallet is in use. If nothing is using it, delete {}",
                    guard.display()
                )
            })?;
        Ok(guard)
    }
    /// Create a wallet, or rebuild one from a backup. Returns the backup code.
    pub fn create(path: &Path, pass: &str, backup: Option<Hash>) -> R<(Self, Zeroizing<String>)> {
        if pass.chars().count() < 8 {
            return Err("use a passphrase of at least 8 characters".into());
        }
        if path.exists() {
            return Err("that wallet file already exists".into());
        }
        let guard = Self::claim(path)?;
        let chain = backup.unwrap_or_else(random);
        let code = Zeroizing::new(hex::encode(chain));
        let data = Data {
            chain,
            slots: vec![],
            sent: vec![],
            held: vec![],
            private: vec![],
            note_chain: note_chain(&chain),
            notes: vec![],
        };
        let w = Self {
            path: path.into(),
            pass: Zeroizing::new(pass.into()),
            data,
            guard,
        };
        w.save()?;
        Ok((w, code))
    }
    pub fn open(path: &Path, pass: &str) -> R<Self> {
        let blob = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let plain = seal::open_pass(pass, &blob)?;
        drop(plain);
        let guard = Self::claim(path)?;
        // Read again now that nobody else can change it.
        let load = || -> R<Data> {
            let blob = std::fs::read(path).map_err(|e| e.to_string())?;
            borsh::from_slice(&seal::open_pass(pass, &blob)?).map_err(|_| "damaged wallet".into())
        };
        match load() {
            Ok(data) => Ok(Self {
                path: path.into(),
                pass: Zeroizing::new(pass.into()),
                data,
                guard,
            }),
            Err(e) => {
                let _ = std::fs::remove_file(&guard);
                Err(e)
            }
        }
    }
    fn save(&self) -> R<()> {
        let plain = Zeroizing::new(borsh::to_vec(&self.data).map_err(|e| e.to_string())?);
        write_private(&self.path, &seal::seal_pass(&self.pass, &plain)?)
    }
    /// A fresh lock to be paid on.
    pub fn address(&mut self) -> R<Hash> {
        let s = step(&mut self.data.chain);
        let lock = s.lock;
        self.data.slots.push(s);
        self.save()?;
        Ok(lock)
    }
    pub fn locks(&self) -> Vec<Hash> {
        self.data.slots.iter().map(|s| s.lock).collect()
    }
    pub fn sent(&self) -> &[Tx] {
        &self.data.sent
    }
    pub fn held(&self) -> &[Tx] {
        &self.data.held
    }
    pub fn private(&self) -> &[String] {
        &self.data.private
    }
    pub fn set_private(&mut self, words: Vec<String>) -> R<()> {
        self.data.private = words;
        self.save()
    }
    /// Sign a payment. `info` is the chain's view of `locks()`, in the same order.
    /// The signed payment is kept and can be sent again as often as needed.
    pub fn pay(&mut self, info: &[LockInfo], to: Vec<Out>) -> R<Tx> {
        let want = to
            .iter()
            .map(|o| o.atoms)
            .try_fold(0, u64::checked_add)
            .ok_or("amount too large")?;
        self.sign(info, to, vec![], false, |have, fee| {
            have >= want.saturating_add(fee)
        })
    }
    /// Sign a payment that only an AI node will see for now, or reuse one that
    /// an earlier job didn't use up.
    pub fn pay_for_job(&mut self, info: &[LockInfo], to: Out) -> R<Tx> {
        if let Some(tx) = self.reusable(&to) {
            return Ok(tx);
        }
        let want = to.atoms;
        self.sign(info, vec![to], vec![], true, |have, fee| {
            have >= want.saturating_add(fee)
        })
    }
    fn reusable(&self, to: &Out) -> Option<Tx> {
        let pays = |o: &Out| o.lock == to.lock && o.atoms >= to.atoms;
        let fits = |t: &&Tx| t.body.to.iter().any(pays);
        self.data.held.iter().find(fits).cloned()
    }

    fn new_notes(&mut self, units: &[u32]) -> Vec<Note> {
        units
            .iter()
            .map(|u| {
                let n = note_step(&mut self.data.note_chain);
                self.data.notes.push(n);
                Note {
                    commitment: n.1,
                    units: *u,
                }
            })
            .collect()
    }
    /// Fresh commitments for someone to pay `atoms` to, privately.
    pub fn private_address(&mut self, atoms: u64) -> R<Vec<Note>> {
        let (units, rest) = pool::split(atoms);
        if rest > 0 || units.is_empty() {
            return Err("private amounts go in steps of 0.1, up to about 16,000".into());
        }
        let notes = self.new_notes(&units);
        self.save()?;
        Ok(notes)
    }
    /// Move coins from public locks into the private pool.
    pub fn hide(&mut self, info: &[LockInfo], atoms: u64) -> R<Tx> {
        let notes = self.private_address(atoms)?;
        self.sign(info, vec![], notes, false, |have, fee| {
            have >= atoms.saturating_add(fee)
        })
    }
    pub fn has_notes(&self) -> bool {
        !self.data.notes.is_empty()
    }
    /// Private coins that can be spent now.
    pub fn hidden(&self, view: &View) -> Vec<pool::Mine> {
        let busy = |n: &Hash| {
            let mut all = self.data.sent.iter().chain(&self.data.held);
            all.any(|t| t.body.spend.iter().any(|s| s.nullifier == *n))
        };
        let mut v = view.mine(&self.data.notes);
        v.retain(|m| !busy(&m.nullifier));
        v
    }
    /// Pay from the private pool, to public locks, to private addresses or both.
    /// The change goes into new private notes.
    pub fn pay_private(&mut self, view: &View, to: Vec<Out>, notes: Vec<Note>) -> R<Tx> {
        let tx = self.sign_private(view, to, notes)?;
        self.data.sent.push(tx.clone());
        self.save()?;
        Ok(tx)
    }
    /// `pay_for_job` from the private pool: the AI node can't see which lock paid.
    pub fn pay_for_job_private(&mut self, view: &View, to: Out) -> R<Tx> {
        if let Some(tx) = self.reusable(&to) {
            return Ok(tx);
        }
        let tx = self.sign_private(view, vec![to], vec![])?;
        self.data.held.push(tx.clone());
        self.save()?;
        Ok(tx)
    }
    fn sign_private(&mut self, view: &View, to: Vec<Out>, notes: Vec<Note>) -> R<Tx> {
        let want = to
            .iter()
            .map(|o| o.atoms)
            .try_fold(pool::atoms(notes.iter().map(|n| n.units)), u64::checked_add)
            .ok_or("amount too large")?;
        let mut have = self.hidden(view);
        have.sort_by_key(|m| std::cmp::Reverse(m.units));
        let (used, change, fee) = (1..=MAX_SPEND.min(have.len()))
            .find_map(|k| {
                // The k-1 largest notes and the smallest last one that is enough.
                (k - 1..have.len()).rev().find_map(|last| {
                    let mut used = have[..k - 1].to_vec();
                    used.push(have[last].clone());
                    let (change, fee) = change(&used, &to, &notes, want)?;
                    Some((used, change, fee))
                })
            })
            .ok_or("not enough private coins in three notes, counting the fee")?;
        let mut body = Body {
            root: view.root(),
            spend: used
                .iter()
                .map(|m| Spent {
                    nullifier: m.nullifier,
                    units: m.units,
                })
                .collect(),
            notes: [notes, self.new_notes(&change)].concat(),
            fee,
            // Nothing is left over, so nobody needs to own this lock.
            ..Body::public(vec![], to, random())
        };
        // Commitments look random, so this order hides which notes are the change.
        body.notes.sort_by_key(|n| n.commitment);
        let id = body.id();
        let proofs = used
            .iter()
            .map(|m| view.prove(m, &id))
            .collect::<R<Vec<_>>>()?;
        Ok(Tx {
            body,
            sigs: vec![],
            proofs,
        })
    }
    /// Drop a private payment the chain can no longer accept because a
    /// competing block replaced the pool it was proved against. Its notes
    /// weren't spent. Payments that used a one-time key are never dropped.
    pub fn forget_private(&mut self, id: &Hash) -> R<()> {
        self.data
            .sent
            .retain(|t| t.id() != *id || !t.body.from.is_empty());
        self.save()
    }
    /// Give up on unused job payments: they go out like any other payment.
    pub fn release(&mut self) -> R<()> {
        let held = std::mem::take(&mut self.data.held);
        self.data.sent.extend(held);
        self.save()
    }
    /// Move everything to a lock that no earlier copy of this wallet can derive.
    /// Returns the payment, if there were coins to move, and the new backup code.
    /// Private coins must leave first (`hidden` empty), because the new backup
    /// code doesn't cover notes made before it.
    pub fn heal(
        &mut self,
        info: &[LockInfo],
        view: Option<&View>,
    ) -> R<(Option<Tx>, Zeroizing<String>)> {
        if !self.data.sent.is_empty() || !self.data.held.is_empty() {
            return Err("wait until earlier payments are confirmed (`wallet release` sends unused AI payments)".into());
        }
        if view.is_some_and(|v| !self.hidden(v).is_empty()) {
            return Err(
                "this doesn't move private coins: send them to a public lock first, then heal"
                    .into(),
            );
        }
        if info.iter().filter(|i| i.atoms > 0).count() > MAX_IO {
            return Err(
                "too many funded locks for one step: send some coins to yourself first".into(),
            );
        }
        let old = self.data.chain;
        let old_notes = self.data.note_chain;
        self.data.chain = hash(&[b"FROZEN-OPUS/HEAL/1", &old, &random::<32>()]);
        self.data.note_chain = note_chain(&self.data.chain);
        let code = Zeroizing::new(hex::encode(self.data.chain));
        if info.iter().all(|i| i.atoms == 0) {
            self.save()?;
            return Ok((None, code));
        }
        match self.sign(info, vec![], vec![], false, |_, _| false) {
            Ok(tx) => Ok((Some(tx), code)),
            Err(e) => {
                self.data.chain = old;
                self.data.note_chain = old_notes;
                Err(e)
            }
        }
    }
    fn sign(
        &mut self,
        info: &[LockInfo],
        to: Vec<Out>,
        notes: Vec<Note>,
        held: bool,
        enough: impl Fn(u64, u64) -> bool,
    ) -> R<Tx> {
        if info.len() != self.data.slots.len() {
            return Err("balances don't match this wallet".into());
        }
        let mut order: Vec<usize> = (0..info.len())
            .filter(|i| info[*i].atoms > 0 && !info[*i].retired)
            .collect();
        order.sort_by_key(|i| std::cmp::Reverse(info[*i].atoms));
        order.truncate(MAX_IO);
        let mut body = Body {
            notes,
            ..Body::public(vec![], to, [0; 32])
        };
        let mut have = 0;
        for i in order {
            body.from.push(self.data.slots[i].lock);
            have += info[i].atoms;
            body.fee = body.min_fee();
            if enough(have, body.fee) {
                break;
            }
        }
        let want = body.to.iter().map(|o| o.atoms).sum::<u64>()
            + pool::atoms(body.notes.iter().map(|n| n.units));
        if have < want.saturating_add(body.fee) || body.from.is_empty() {
            return Err("not enough confirmed coins".into());
        }
        let next = step(&mut self.data.chain);
        body.next = next.lock;
        self.data.slots.push(next);
        let id = body.id();
        let mut sigs = vec![];
        for l in &body.from {
            let at = self
                .data
                .slots
                .iter()
                .position(|s| s.lock == *l)
                .expect("own lock");
            sigs.push(self.data.slots.remove(at).key.sign(&id));
        }
        let tx = Tx {
            body,
            sigs,
            proofs: vec![],
        };
        if held {
            self.data.held.push(tx.clone());
        } else {
            self.data.sent.push(tx.clone());
        }
        self.save()?; // before anyone sees the signature
        Ok(tx)
    }
    /// Forget payments that the chain has confirmed: every lock and nullifier in them is used.
    pub fn settle(&mut self, confirmed: impl Fn(&Hash) -> bool) -> R<()> {
        let count = |d: &Data| d.sent.len() + d.held.len();
        let before = count(&self.data);
        let waiting = |tx: &Tx| {
            let notes = tx.body.spend.iter().map(|s| &s.nullifier);
            !tx.body.from.iter().chain(notes).all(&confirmed)
        };
        self.data.sent.retain(waiting);
        self.data.held.retain(waiting);
        if count(&self.data) != before {
            self.save()?;
        }
        Ok(())
    }
    /// After a restore: find this wallet's private notes in the pool.
    pub fn rescan_private(&mut self, view: &View) -> R<()> {
        let mut chain = self.data.note_chain;
        let (mut run, mut missed) = (vec![], 0);
        while missed < GAP {
            let n = note_step(&mut chain);
            run.push(n);
            missed += 1;
            if view.holds(&n.1) {
                self.data.notes.append(&mut run);
                self.data.note_chain = chain;
                missed = 0;
            }
        }
        self.save()
    }
    /// After a restore: walk the chain of locks, asking which ones were used.
    pub fn rescan(&mut self, mut ask: impl FnMut(&[Hash]) -> R<Vec<LockInfo>>) -> R<()> {
        let mut chain = self.data.chain;
        let mut found = vec![];
        loop {
            let mut slots = vec![];
            let mut after = vec![];
            for _ in 0..GAP {
                slots.push(step(&mut chain));
                after.push(chain);
            }
            let info = ask(&slots.iter().map(|s| s.lock).collect::<Vec<_>>())?;
            if info.len() != slots.len() {
                return Err("the node gave a wrong answer".into());
            }
            let Some(last) = info.iter().rposition(|i| *i != LockInfo::default()) else {
                break;
            };
            chain = after[last];
            found.extend(
                slots
                    .into_iter()
                    .zip(info)
                    .take(last + 1)
                    .filter(|(_, i)| !i.retired)
                    .map(|(s, _)| s),
            );
            self.data.chain = chain;
        }
        self.data.slots.extend(found);
        self.save()
    }
}

/// Change notes and fee for spending `used`, or None if it isn't enough.
/// What is too small for a note goes to the fee.
fn change(used: &[pool::Mine], to: &[Out], notes: &[Note], want: u64) -> Option<(Vec<u32>, u64)> {
    let have = pool::atoms(used.iter().map(|m| m.units));
    let mut body = Body::public(vec![], to.to_vec(), [0; 32]);
    body.spend = used
        .iter()
        .map(|m| Spent {
            nullifier: m.nullifier,
            units: m.units,
        })
        .collect();
    let mut fee = 0;
    loop {
        let (units, rest) = pool::split(have.checked_sub(want)?.checked_sub(fee)?);
        body.notes = notes.to_vec();
        body.notes.extend(units.iter().map(|u| Note {
            commitment: [0; 32],
            units: *u,
        }));
        let need = body.min_fee();
        if fee + rest >= need {
            return (rest < UNIT + need).then_some((units, fee + rest));
        }
        fee = need.max(fee + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("frozen-opus-{}-{name}", hex::encode(random::<6>())));
        std::fs::create_dir(&d).unwrap();
        d.join("w.fz")
    }
    fn has(atoms: u64) -> LockInfo {
        LockInfo {
            atoms,
            ..Default::default()
        }
    }
    #[test]
    fn a_key_signs_once_and_leaves_the_file() {
        let p = file("once");
        let (mut w, _) = Wallet::create(&p, "long enough", None).unwrap();
        let a = w.address().unwrap();
        assert!(
            Wallet::open(&p, "long enough").is_err(),
            "one user at a time"
        );
        let to = vec![Out {
            lock: [4; 32],
            atoms: 10,
        }];
        let tx = w.pay(&[has(1_000_000)], to.clone()).unwrap();
        tx.well_formed().unwrap();
        assert_eq!(tx.body.from, [a]);
        drop(w);
        let mut w = Wallet::open(&p, "long enough").unwrap();
        assert_eq!(
            w.locks(),
            [tx.body.next],
            "the spent key is gone, the next one is here"
        );
        assert_eq!(w.sent(), std::slice::from_ref(&tx));
        assert!(w.pay(&[has(0)], to).is_err());
        w.settle(|l| *l == a).unwrap();
        assert!(w.sent().is_empty());
        drop(w);
        assert!(Wallet::open(&p, "wrong passphrase").is_err());
        assert!(
            Wallet::open(&p, "long enough").is_ok(),
            "a failed open leaves no guard behind"
        );
    }
    #[test]
    fn a_refused_job_costs_nothing_twice() {
        let (mut w, _) = Wallet::create(&file("held"), "long enough", None).unwrap();
        let a = w.address().unwrap();
        let price = |atoms| Out {
            lock: [4; 32],
            atoms,
        };
        let tx = w.pay_for_job(&[has(1_000_000)], price(10)).unwrap();
        assert!(w.sent().is_empty(), "it isn't broadcast on its own");
        assert_eq!(
            w.pay_for_job(&[has(0)], price(10)).unwrap(),
            tx,
            "the next job reuses it"
        );
        assert!(w.pay_for_job(&[has(0)], price(11)).is_err());
        assert!(w.heal(&[has(0)], None).is_err());
        w.release().unwrap();
        assert_eq!((w.sent().len(), w.held().len()), (1, 0));
        w.settle(|l| *l == a).unwrap();
        assert!(w.sent().is_empty());
    }
    #[test]
    fn backup_restores_until_healed() {
        let (mut w, code) = Wallet::create(&file("a"), "long enough", None).unwrap();
        let a = w.address().unwrap();
        let tx = w.pay(&[has(1_000_000)], vec![]).unwrap();
        let next = tx.body.next;
        w.settle(|_| true).unwrap();
        let view = move |extra: Hash| {
            move |ls: &[Hash]| {
                Ok(ls
                    .iter()
                    .map(|l| match l {
                        l if *l == a => LockInfo {
                            retired: true,
                            ..Default::default()
                        },
                        l if *l == next || *l == extra => has(900_000),
                        _ => LockInfo::default(),
                    })
                    .collect())
            }
        };
        let old = crate::unhex32(&code).unwrap();
        let (mut r, _) = Wallet::create(&file("b"), "long enough", Some(old)).unwrap();
        r.rescan(view([0; 32])).unwrap();
        assert_eq!(r.locks(), [next]);
        assert_eq!(
            r.address().unwrap(),
            w.address().unwrap(),
            "both continue the same chain"
        );
        let (tx, fresh) = w.heal(&[has(900_000), has(0)], None).unwrap();
        let healed = tx.unwrap().body.next;
        let (mut thief, _) = Wallet::create(&file("c"), "long enough", Some(old)).unwrap();
        thief.rescan(view(healed)).unwrap();
        assert!(
            !thief.locks().contains(&healed),
            "the old backup can't reach healed coins"
        );
        let (mut owner, _) =
            Wallet::create(&file("d"), "long enough", crate::unhex32(&fresh).ok()).unwrap();
        owner.rescan(view(healed)).unwrap();
        assert_eq!(owner.locks(), [healed]);
    }
    /// A one-user chain: transactions go straight into a pool.
    #[test]
    fn private_coins_in_the_wallet() {
        let mut p = pool::Pool::default();
        let put = |p: &mut pool::Pool, tx: &Tx| {
            tx.well_formed().unwrap();
            p.check(&tx.body.root, &tx.body.spend, &tx.body.notes)
                .unwrap();
            p.apply(&tx.body.spend, &tx.body.notes).unwrap();
            p.seal_block();
            View::new(p.notes.clone(), p.spent_list.clone(), &p.root()).unwrap()
        };
        let sum = |w: &Wallet, v: &View| pool::atoms(w.hidden(v).iter().map(|m| m.units));
        let (mut w, code) = Wallet::create(&file("p"), "long enough", None).unwrap();
        w.address().unwrap();
        assert!(w.hide(&[has(100 * UNIT)], UNIT / 2).is_err());
        let tx = w.hide(&[has(100 * UNIT)], 87 * UNIT).unwrap();
        let v = put(&mut p, &tx);
        w.settle(|_| true).unwrap();
        assert_eq!(sum(&w, &v), 87 * UNIT);

        let (mut friend, _) = Wallet::create(&file("q"), "long enough", None).unwrap();
        let ask = friend.private_address(13 * UNIT).unwrap();
        let ask = pool::parse_address(&pool::address(&ask)).unwrap();
        let tx = w.pay_private(&v, vec![], ask).unwrap();
        assert!(tx.body.to.is_empty() && tx.body.from.is_empty());
        assert!(tx.body.fee >= tx.body.min_fee());
        assert!(
            sum(&w, &v) < 87 * UNIT,
            "waiting notes aren't offered again"
        );
        let v = put(&mut p, &tx);
        w.settle(|n| v.spent(n)).unwrap();
        assert!(w.sent().is_empty());
        assert_eq!(sum(&friend, &v), 13 * UNIT);
        assert_eq!(sum(&w, &v), 87 * UNIT - 13 * UNIT - tx.body.fee);

        assert!(w.heal(&[has(0)], Some(&v)).is_err());
        let (mut back, _) =
            Wallet::create(&file("r"), "long enough", crate::unhex32(&code).ok()).unwrap();
        back.rescan_private(&v).unwrap();
        assert_eq!(
            sum(&back, &v),
            sum(&w, &v),
            "the backup covers private coins"
        );

        // Pay an AI node: held, reusable, and dropped if its root disappears.
        let price = Out {
            lock: [4; 32],
            atoms: UNIT,
        };
        let tx = w.pay_for_job_private(&v, price.clone()).unwrap();
        assert_eq!(w.pay_for_job_private(&v, price).unwrap(), tx);
        w.release().unwrap();
        let before = sum(&w, &v);
        w.forget_private(&tx.id()).unwrap();
        assert!(w.sent().is_empty() && sum(&w, &v) > before);
        let all = vec![Out {
            lock: [5; 32],
            atoms: 87 * UNIT,
        }];
        assert!(w.pay_private(&v, all, vec![]).is_err());
    }
}
