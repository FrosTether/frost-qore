//! Reward sheets: one list of payouts from the held training coins, for
//! people who ran Frozen AI in one round.
//!
//! The chain does not judge AI work and this module does not change that. A
//! sheet is only a plan that the payout keys read. Each line still needs its
//! own three approvals (payout.rs), and lines are paid one at a time, in
//! order, starting at the payout number the sheet names. Frozen AI writes the
//! sheet after checking the round's claims (`frozen reward check`).
//!
//! ```text
//! QOIN/AI-REWARDS/1
//! round=<64 hex: the Frozen AI round the claims answered>
//! part=training
//! start=<the training payout number of the first line>
//! pay=<64 hex: a Qoin.me lock> <atoms>
//! ```
use super::*;
use payout::Part;

pub const FIRST_LINE: &str = "QOIN/AI-REWARDS/1";
/// The node lists the newest 100 payouts, so a sheet stays well inside that.
pub const MAX_LINES: usize = 64;
pub const MAX_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub round: Hash,
    pub part: Part,
    pub start: u64,
    pub lines: Vec<(Hash, u64)>,
}

/// A payout already made from a part: its number, recipient and atoms.
pub type Made = (u64, Hash, u64);

impl Sheet {
    pub fn parse(text: &str) -> R<Self> {
        if text.len() > MAX_BYTES {
            return Err("reward sheet is too long");
        }
        let mut rows = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        if rows.next() != Some(FIRST_LINE) {
            return Err("not a QOIN/AI-REWARDS/1 sheet");
        }
        let (mut round, mut part, mut start, mut lines) = (None, None, None, Vec::new());
        for row in rows {
            let (key, value) = row.split_once('=').ok_or("bad reward sheet line")?;
            match key {
                "round" if round.is_none() => round = Some(parse_hash(value)?),
                "part" if part.is_none() => part = Some(Part::parse(value)?),
                "start" if start.is_none() => start = Some(value.parse().map_err(|_| "bad start")?),
                "pay" => {
                    let (to, atoms) = value.split_once(' ').ok_or("bad pay line")?;
                    let atoms: u64 = atoms.trim().parse().map_err(|_| "bad pay amount")?;
                    lines.push((parse_hash(to)?, atoms));
                }
                _ => return Err("bad reward sheet line"),
            }
        }
        let sheet = Self {
            round: round.ok_or("sheet names no round")?,
            part: part.ok_or("sheet names no part")?,
            start: start.ok_or("sheet names no start")?,
            lines,
        };
        sheet.check()?;
        Ok(sheet)
    }

    fn check(&self) -> R<()> {
        if self.part != Part::Training {
            return Err("reward sheets pay from the training part only");
        }
        if self.round == EMPTY {
            return Err("sheet names no round");
        }
        if self.lines.is_empty() || self.lines.len() > MAX_LINES {
            return Err("a sheet pays 1 to 64 lines");
        }
        let mut seen = std::collections::BTreeSet::new();
        for (to, atoms) in &self.lines {
            if *to == EMPTY || *atoms == 0 {
                return Err("bad pay line");
            }
            if !seen.insert(*to) {
                return Err("an address is on the sheet twice");
            }
        }
        self.total().map(|_| ())
    }

    pub fn total(&self) -> R<u64> {
        self.lines.iter().try_fold(0u64, |sum, (_, a)| sum.checked_add(*a)).ok_or("sheet total overflows")
    }

    /// The same text every key holder should have, so they can compare.
    pub fn text(&self) -> String {
        let mut out = format!(
            "{FIRST_LINE}\nround={}\npart={}\nstart={}\n",
            hex::encode(self.round),
            self.part.name(),
            self.start
        );
        for (to, atoms) in &self.lines {
            out += &format!("pay={} {atoms}\n", hex::encode(to));
        }
        out
    }
    pub fn digest(&self) -> Hash {
        hash(&[b"QOIN/AI-REWARDS/1", self.text().as_bytes()])
    }

    /// The line to approve now, given the part's next payout number and the
    /// payouts it has made. None once every line is paid. Refuses if a payout
    /// that isn't this sheet's line took one of its numbers, because then the
    /// lines after it would pay the wrong people.
    pub fn next(&self, serial: u64, made: &[Made]) -> R<Option<(usize, Hash, u64)>> {
        if serial < self.start {
            return Err("this sheet starts at a later payout");
        }
        let done = serial - self.start;
        let checked = done.min(self.lines.len() as u64);
        for n in 0..checked {
            let (to, atoms) = self.lines[n as usize];
            let paid = made.iter().find(|m| m.0 == self.start + n).ok_or("can't see every earlier payout of this sheet")?;
            if (paid.1, paid.2) != (to, atoms) {
                return Err("another payout came between this sheet's lines");
            }
        }
        if done >= self.lines.len() as u64 {
            return Ok(None);
        }
        let (to, atoms) = self.lines[done as usize];
        Ok(Some((done as usize, to, atoms)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sheet() -> Sheet {
        Sheet { round: [7; 32], part: Part::Training, start: 2, lines: vec![([1; 32], 50), ([2; 32], 49)] }
    }
    #[test]
    fn text_round_trips_and_bad_sheets_are_refused() {
        let s = sheet();
        assert_eq!(Sheet::parse(&s.text()).unwrap(), s);
        assert_eq!(s.total().unwrap(), 99);
        let t = s.text();
        for (bad, why) in [
            (t.replace(FIRST_LINE, "QOIN/AI-REWARDS/2"), "not a QOIN/AI-REWARDS/1 sheet"),
            (t.replace("part=training", "part=audit"), "reward sheets pay from the training part only"),
            (t.replace(" 50\n", " 0\n"), "bad pay line"),
            (t.replace(&hex::encode([2u8; 32]), &hex::encode([1u8; 32])), "an address is on the sheet twice"),
            (t.replace(&hex::encode([7u8; 32]), &hex::encode([0u8; 32])), "sheet names no round"),
            (t.replace("start=2\n", ""), "sheet names no start"),
            (t.lines().take(4).collect::<Vec<_>>().join("\n"), "a sheet pays 1 to 64 lines"),
            (t.clone() + "start=3\n", "bad reward sheet line"),
            (t.replace(" 49\n", &format!(" {}\n", u64::MAX)), "sheet total overflows"),
        ] {
            assert_eq!(Sheet::parse(&bad).err(), Some(why), "{bad}");
        }
        let many: String = (1..=65u8).map(|n| format!("pay={} 1\n", hex::encode([n; 32]))).collect();
        let head = t.split("pay=").next().unwrap();
        assert_eq!(Sheet::parse(&(head.to_string() + &many)).err(), Some("a sheet pays 1 to 64 lines"));
    }
    /// Written by frozen-ai's `reward.sheet`, so the two repos agree on the format.
    #[test]
    fn reads_a_sheet_frozen_ai_wrote() {
        let text = "QOIN/AI-REWARDS/1
round=bd102d440709003c1154f15079478d09b72629129aacc5b6282c215ab41703a5
part=training
start=1
pay=084fed08b978af4d7d196a7446a86b58009e636b611db16211b65a9aadff29c5 333333334
pay=4bf5122f344554c53bde2ebb8cd2b7e3d1600ad631c385a5d7cce23c7785459a 333333334
pay=dbc1b4c900ffe48d575b5da5c638040125f65db0fe3e24494b76ea986457d986 333333333
";
        let s = Sheet::parse(text).unwrap();
        assert_eq!((s.start, s.lines.len(), s.total().unwrap()), (1, 3, 1_000_000_001));
        assert_eq!(s.text(), text);
    }
    #[test]
    fn lines_go_in_order_and_a_stranger_payout_stops_the_sheet() {
        let s = sheet();
        assert_eq!(s.next(1, &[]).err(), Some("this sheet starts at a later payout"));
        assert_eq!(s.next(2, &[]).unwrap(), Some((0, [1; 32], 50)));
        let first = (2, [1; 32], 50);
        assert_eq!(s.next(3, &[first]).unwrap(), Some((1, [2; 32], 49)));
        assert_eq!(s.next(4, &[first, (3, [2; 32], 49)]).unwrap(), None);
        assert_eq!(s.next(3, &[(2, [9; 32], 50)]).err(), Some("another payout came between this sheet's lines"));
        assert_eq!(s.next(3, &[(2, [1; 32], 51)]).err(), Some("another payout came between this sheet's lines"));
        assert_eq!(s.next(3, &[]).err(), Some("can't see every earlier payout of this sheet"));
    }
}
