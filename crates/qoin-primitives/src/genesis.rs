//! Genesis charter for a private test chain (GENESIS-TEST).
//!
//! The charter is a small public text file. Its hash is the network id, which
//! block 0 names as its parent, so the first block, its WAV and every later
//! signature commit to every byte of it. A process loads at most one charter.
//! Zero value only: a chain with value needs its own reviewed network.
use crate::{hash, imprint, tape_b::CHARTER_HZ, Hash};
use std::sync::OnceLock;

pub const FIRST_LINE: &str = "QOIN TEST GENESIS CHARTER 2";
/// The rules a charter chain runs. Change this label with any rule change.
const RULES: &[u8] = b"fair-launch-v6/split-65-20-10-5/payout-2-of-3/sine-window-288/frostsync40/nine-tones-3/min-300-aim-330-half-3600/cap-33000000/recover-slh192";
pub const MAX_BYTES: usize = 2048;
pub const MAX_INVITE_KEYS: usize = 9;
/// A charter names this many payout keys, or none.
pub const PAYOUT_KEYS: usize = 3;
/// How many of them must approve a payout. Not adjustable per chain.
pub const PAYOUT_THRESHOLD: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Charter {
    pub network: Hash,
    pub name: String,
    /// The carrier block 0 plays, in Hz: one of CHARTER_HZ.
    pub tone: u64,
    /// Earliest timestamp of block 0, in Unix seconds.
    pub not_before: u64,
    /// What the founder imprinted on block 0: a tone they chose or a bioscan.
    /// Nobody can tell which from this commitment (imprint.rs).
    pub imprint: Hash,
    /// Signatures an invite needs. Zero means no invite authority was named.
    pub invite_threshold: u8,
    /// Locks (addresses) of the ML-DSA-87 invite keys, ascending.
    pub invite_keys: Vec<Hash>,
    /// Locks of the three ML-DSA-87 payout keys, ascending. Empty: the held
    /// training and audit coins can never be paid out on this chain.
    pub payout_keys: Vec<Hash>,
}

/// The solfeggio index (0..=8) an invite's seed lands on.
pub fn carrier(seed: &Hash) -> u8 {
    (u64::from_le_bytes(seed[..8].try_into().unwrap()) % 9) as u8
}

impl Charter {
    /// One accepted spelling: fixed line order, LF endings, no spare bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("charter too long");
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "charter is not text")?;
        let mut lines = text.strip_suffix('\n').ok_or("charter must end with a newline")?.split('\n');
        if lines.next() != Some(FIRST_LINE) {
            return Err("not a test genesis charter");
        }
        let mut field = |key: &str| {
            lines.next().and_then(|l| l.strip_prefix(key)).and_then(|l| l.strip_prefix('='))
                .ok_or("charter lines missing or out of order")
        };
        let name = field("name")?.to_owned();
        if !(1..=32).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err("charter name: 1-32 letters, digits or hyphens");
        }
        let tone = field("tone")?;
        let tone = CHARTER_HZ.into_iter().find(|hz| hz.to_string() == tone)
            .ok_or("quaron tone: a charter must name one of the nine solfeggio tones, in Hz")?;
        let not_before = number(field("not-before")?)?;
        if field("dedication")? != imprint::LOVE_ALWAYS {
            return Err("charter dedication is not the Love Always recording");
        }
        let imprint = key(field("imprint")?)?;
        let invite_threshold = u8::try_from(number(field("invite-threshold")?)?).map_err(|_| "invite threshold")?;
        let (mut invite_keys, mut payout_keys) = (Vec::new(), Vec::new());
        for line in lines {
            let (raw, keys) = match line.split_once('=') {
                Some(("invite-key", k)) if payout_keys.is_empty() => (k, &mut invite_keys),
                Some(("payout-key", k)) => (k, &mut payout_keys),
                _ => return Err("unknown or misplaced charter line"),
            };
            keys.push(key(raw)?);
        }
        if invite_keys.len() > MAX_INVITE_KEYS || invite_keys.windows(2).any(|w| w[0] >= w[1]) {
            return Err("invite keys must be unique, sorted and at most nine");
        }
        if !matches!(payout_keys.len(), 0 | PAYOUT_KEYS) || payout_keys.windows(2).any(|w| w[0] >= w[1]) {
            return Err("name five different payout keys, sorted, or none");
        }
        if usize::from(invite_threshold) > invite_keys.len() || (invite_threshold == 0) != invite_keys.is_empty() {
            return Err("invite threshold must be 1 to the number of invite keys, or 0 with none");
        }
        Ok(Self {
            network: hash(&[b"QOIN/GENESIS-TEST/1", &(RULES.len() as u64).to_le_bytes(), RULES, bytes]),
            name,
            tone,
            not_before,
            imprint,
            invite_threshold,
            invite_keys,
            payout_keys,
        })
    }
    pub fn tone_hz(&self) -> u64 {
        self.tone
    }
}

/// Nonzero, in the one accepted spelling.
fn key(s: &str) -> Result<Hash, &'static str> {
    let raw: Hash = hex::decode(s).ok().and_then(|k| k.try_into().ok()).ok_or("charter key: 64 hex characters")?;
    if hex::encode(raw) != s || raw == [0; 32] {
        return Err("charter key: 64 lowercase hex characters");
    }
    Ok(raw)
}
fn number(s: &str) -> Result<u64, &'static str> {
    s.parse::<u64>().ok().filter(|n| n.to_string() == s).ok_or("charter number")
}

static ACTIVE: OnceLock<Charter> = OnceLock::new();

/// Load the charter this process runs on. Loading a different one later fails.
pub fn activate(bytes: &[u8]) -> Result<&'static Charter, &'static str> {
    let charter = Charter::parse(bytes)?;
    if ACTIVE.get_or_init(|| charter.clone()) != &charter {
        return Err("another charter is already loaded");
    }
    active().ok_or("no charter loaded")
}
pub fn active() -> Option<&'static Charter> {
    ACTIVE.get()
}
pub fn network() -> Option<Hash> {
    active().map(|c| c.network)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(tone: &str, threshold: &str, keys: &[u8]) -> String {
        let mut s = format!("{FIRST_LINE}\nname=unit\ntone={tone}\nnot-before=1700000000\ndedication={}\nimprint={}\ninvite-threshold={threshold}\n", imprint::LOVE_ALWAYS, "07".repeat(32));
        for k in keys {
            s += &format!("invite-key={}\n", hex::encode([*k; 32]));
        }
        s
    }
    #[test]
    fn one_spelling_and_every_byte_counts() {
        let good = text("528", "2", &[1, 2, 3]);
        let c = Charter::parse(good.as_bytes()).unwrap();
        assert_eq!((c.tone, c.tone_hz(), c.invite_threshold, c.invite_keys.len()), (528, 528, 2, 3));
        assert!(Charter::parse(text("963", "0", &[]).as_bytes()).is_ok());
        assert!(Charter::parse(text("432", "0", &[]).as_bytes()).unwrap_err().starts_with("quaron"));
        let ids: std::collections::BTreeSet<_> = [
            good.clone(),
            text("417", "2", &[1, 2, 3]),
            text("528", "1", &[1, 2, 3]),
            text("528", "2", &[1, 2, 4]),
            good.replace("unit", "unit2"),
            good.replace("1700000000", "1700000001"),
            good.replace("0707", "0808"),
        ].iter().map(|t| Charter::parse(t.as_bytes()).unwrap().network).collect();
        assert_eq!(ids.len(), 7);
        for bad in [
            text("440", "2", &[1, 2, 3]),
            text("528", "4", &[1, 2, 3]),
            text("528", "0", &[1]),
            text("528", "1", &[]),
            text("528", "02", &[1, 2, 3]),
            text("528", "2", &[2, 1, 3]),
            text("528", "2", &[1, 1, 3]),
            text("528", "1", &[0]),
            text("528", "1", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
            good.replace(&"07".repeat(32), &"00".repeat(32)),
            good.replace("imprint=", "imprint-none="),
            good.replace("6214f1", "6214f2"),
            good.trim_end().to_owned(),
            good.clone() + "\n",
            good.replace('\n', "\r\n"),
            good.replace("TEST ", ""),
            good.replace("0303", "030A"),
        ] {
            assert!(Charter::parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }
    #[test]
    fn a_seed_can_name_its_tone() {
        use crate::tape_b::{derive_params, name_tone, TrackWave};
        let plain = hash(&[b"seed"]);
        for hz in CHARTER_HZ {
            let mut seed = plain;
            name_tone(&mut seed, hz);
            let p = derive_params(&seed);
            assert_eq!((p.f_l_nhz, p.f_r_nhz), (hz * 1_000_000_000, (hz + 4) * 1_000_000_000));
            assert_eq!(p.phase0_l, derive_params(&plain).phase0_l);
            // The 40 Hz sync at both ends is the same on every tape.
            assert_eq!(TrackWave::new(&seed).frequencies(3), (40_000_000_000, 40_000_000_000));
            assert_eq!(TrackWave::new(&seed).frequencies(4).0, hz * 1_000_000_000);
        }
        // Anything but an allowed tone is an ordinary seed.
        let mut other = plain;
        other[..8].copy_from_slice(b"TONE0440");
        assert_eq!(derive_params(&other).f_l_nhz / 1_000_000_000, crate::tape_b::SOLFEGGIO_HZ[usize::from(carrier(&other))]);
    }
    #[test]
    fn three_payout_keys_or_none() {
        let with = |keys: &[u8]| {
            let mut s = text("528", "1", &[1]);
            for k in keys { s += &format!("payout-key={}\n", hex::encode([*k; 32])); }
            s
        };
        assert_eq!(Charter::parse(with(&[1, 2, 3]).as_bytes()).unwrap().payout_keys.len(), 3);
        assert!(Charter::parse(with(&[]).as_bytes()).unwrap().payout_keys.is_empty());
        for bad in [&[1, 2][..], &[1, 2, 3, 4], &[1, 2, 3, 4, 5], &[1, 1, 2], &[2, 1, 3], &[0, 1, 2]] {
            assert!(Charter::parse(with(bad).as_bytes()).is_err(), "{bad:?}");
        }
        let late = with(&[1, 2, 3]) + &format!("invite-key={}\n", hex::encode([9; 32]));
        assert!(Charter::parse(late.as_bytes()).is_err());
    }
    #[test]
    fn carrier_matches_the_tape_layout() {
        use crate::tape_b::SOLFEGGIO_HZ;
        for n in 0..=255u8 {
            let seed = hash(&[&[n]]);
            assert_eq!(crate::tape_b::derive_params(&seed).f_l_nhz, SOLFEGGIO_HZ[usize::from(carrier(&seed))] * 1_000_000_000);
        }
    }
}
