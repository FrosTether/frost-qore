//! Payouts from the held training and audit coins. A test genesis charter names
//! three keys. Each approval is a signed record in a block, and the second one that
//! names the same part, address and amount pays it. Nothing here looks at AI work.
use std::collections::BTreeMap;
use super::*;
use qoin_primitives::genesis::{Charter, PAYOUT_THRESHOLD};

/// An approval lapses after this many blocks (7 days at 300 s).
pub const APPROVAL_BLOCKS: u64 = 2_016;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Training,
    Audit,
}
impl Part {
    pub const ALL: [Self; 2] = [Self::Training, Self::Audit];
    pub fn name(self) -> &'static str {
        match self {
            Self::Training => "training",
            Self::Audit => "audit",
        }
    }
    pub fn parse(name: &str) -> R<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name).ok_or("part is training or audit")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub recipient: Hash,
    pub amount: u64,
    pub height: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paid {
    pub part: Part,
    pub recipient: Hash,
    pub amount: u64,
    pub height: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Payouts {
    /// One standing approval per part and key, so this never exceeds ten.
    approvals: BTreeMap<(Part, Hash), Approval>,
    pub paid: Vec<Paid>,
}
impl Payouts {
    /// How many payouts a part has made. Approvals name this number, so one
    /// that was used or left over can't count toward a later payout.
    pub fn serial(&self, part: Part) -> u64 {
        self.paid.iter().filter(|p| p.part == part).count() as u64
    }
    /// Drop every standing approval by `signer`, as when its key is replaced.
    pub(crate) fn forget(&mut self, signer: &Hash) {
        self.approvals.retain(|(_, s), _| s != signer);
    }
    /// Approvals that still count in the block at `height`.
    pub fn standing(&self, height: u64) -> impl Iterator<Item = (Part, Hash, &Approval)> {
        self.approvals
            .iter()
            .filter(move |(_, a)| height - a.height <= APPROVAL_BLOCKS)
            .map(|(&(part, signer), a)| (part, signer, a))
    }
}

/// 23 tag bytes, the part, then the serial. No coin id can start with the tag.
fn input(part: Part, serial: u64) -> Hash {
    let mut out = hash(&[b"QOIN/PAYOUT/1".as_slice()]);
    out[23] = part as u8;
    out[24..].copy_from_slice(&serial.to_le_bytes());
    out
}
pub(crate) fn is_input(id: &Hash) -> bool {
    id[..23] == input(Part::Training, 0)[..23]
}

impl Payment {
    /// One key's approval to pay `amount` held atoms to `to`.
    pub fn approve(net: &Hash, anchor: Hash, sk: &Secret, part: Part, serial: u64, to: Hash, amount: u64) -> R<Self> {
        if *net == EMPTY || anchor == EMPTY || to == EMPTY || amount == 0 {
            return Err("invalid payout approval");
        }
        Self::signed(net, sk, input(part, serial), to, amount, 0, Some(anchor))
    }
    /// The part and serial this approves, if it is a payout approval.
    pub fn approval(&self) -> R<Option<(Part, u64)>> {
        if !is_input(&self.input) {
            return Ok(None);
        }
        let part = Part::ALL.into_iter().find(|p| *p as u8 == self.input[23]);
        match part {
            Some(p) if self.anchor.is_some() && !self.sine && self.recipient != EMPTY && self.amount != 0 && self.fee == 0 => {
                Ok(Some((p, u64::from_le_bytes(self.input[24..].try_into().unwrap()))))
            }
            _ => Err("invalid payout approval"),
        }
    }
}

impl State {
    fn payout_charter(&self) -> R<&'static Charter> {
        genesis::active()
            .filter(|c| c.network == self.net && !c.payout_keys.is_empty())
            .ok_or("this chain names no payout keys")
    }
    pub fn held(&self, part: Part) -> u64 {
        match part {
            Part::Training => self.training,
            Part::Audit => self.audit,
        }
    }
    /// Check an approval against this state and return who signed it.
    pub(super) fn check_approval(&self, t: &Payment, part: Part, serial: u64) -> R<Hash> {
        let charter = self.payout_charter()?;
        let signer = lock(ML, &t.key)?;
        if self.replaced.contains_key(&signer) {
            return Err("this key was replaced by its recovery key");
        }
        // A recovered payout key's role passes to the key that replaced it.
        if !charter.payout_keys.iter().any(|k| self.holder(*k) == signer) {
            return Err("not one of the payout keys the genesis named");
        }
        if serial != self.payouts.serial(part) {
            return Err("approval is for another payout");
        }
        if t.amount > self.held(part) {
            return Err("payout is more than the chain holds for it");
        }
        if self.payouts.standing(self.next).any(|(p, s, a)| (p, s, a.recipient, a.amount) == (part, signer, t.recipient, t.amount)) {
            return Err("this key already approved this payout");
        }
        check(ML, &t.key, &t.message(&self.net), &t.sig)?;
        Ok(signer)
    }
    /// Record a checked approval on the next state, and pay if it is the third.
    pub(super) fn record_approval(&mut self, t: &Payment, part: Part, signer: Hash) -> R<()> {
        let height = self.next;
        self.payouts.approvals.retain(|_, a| height - a.height <= APPROVAL_BLOCKS);
        // A key that changes its mind replaces its own approval.
        self.payouts.approvals.insert((part, signer), Approval { recipient: t.recipient, amount: t.amount, height });
        let agreed = self
            .payouts
            .standing(height)
            .filter(|(p, _, a)| (*p, a.recipient, a.amount) == (part, t.recipient, t.amount))
            .count();
        if agreed < PAYOUT_THRESHOLD {
            return Ok(());
        }
        let held = match part {
            Part::Training => &mut self.training,
            Part::Audit => &mut self.audit,
        };
        *held = held.checked_sub(t.amount).ok_or("payout is more than the chain holds for it")?;
        let unlock = height.checked_add(mainnet::COINBASE_MATURITY).ok_or("height overflow")?;
        self.credit(t.id(&self.net), t.recipient, t.amount, unlock)?;
        self.payouts.approvals.retain(|(p, _), _| *p != part);
        self.payouts.paid.push(Paid { part, recipient: t.recipient, amount: t.amount, height });
        Ok(())
    }
}
