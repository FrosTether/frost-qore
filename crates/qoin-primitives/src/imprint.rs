//! Imprints and the dedication: 32-byte commitments a genesis charter carries.
//!
//! Everyone imprints exactly one thing: a solfeggio tone they pick (mode 1) or
//! a bioscan (mode 2). Both become SHA3-256 over a fresh 32-byte blind, so the
//! commitment shows neither which mode was used nor anything about the person,
//! and two scans of one face never match. That also means a chain cannot check
//! the choice; `Opening` enforces it where the imprint is made.
//!
//! The scan is twelve face proportions from FrostGTA or Deacon's Garage
//! (FACE_MORPH_HEX_V1). They are hashed on the device and dropped. The opening
//! that stays with its owner holds a salted digest, never the proportions.
use crate::{hash, tape_b::SOLFEGGIO_HZ, Hash};

const LEAF: &[u8] = b"FROSTCHAIN/IMPRINT/v1/leaf";
const TONE: &[u8] = b"FROSTCHAIN/IMPRINT/v1/tone";
const SCAN: &[u8] = b"FROSTCHAIN/IMPRINT/v1/bioscan";
const MAGIC: &[u8; 4] = b"FIM1";
/// Packed FACE_MORPH_HEX_V1: twelve of (4-byte axis, little-endian f32).
pub const SCAN_BYTES: usize = 96;
const AXES: [[u8; 4]; 12] = [
    [0x0d, 0x1e, 0x1e, 0x17], [0x42, 0x67, 0xdd, 0x15], [0x8a, 0x4f, 0x2c, 0x91], [0xc1, 0x9e, 0x03, 0xb4],
    [0x5f, 0x3b, 0x81, 0xd2], [0x9e, 0x20, 0xa7, 0xc6], [0x3b, 0x7d, 0x44, 0xe1], [0x7c, 0x11, 0xf8, 0xa9],
    [0x2d, 0x88, 0xb5, 0x04], [0xe4, 0x09, 0xc3, 0x1a], [0x61, 0xa2, 0xd9, 0xf7], [0xb0, 0x5e, 0x72, 0x8c],
];

/// What an owner keeps to show later what they imprinted. Private.
#[derive(Clone, PartialEq, Eq)]
pub struct Opening {
    mode: u8,
    blind: Hash,
    digest: Hash,
}
impl Opening {
    /// `blind` must be fresh secure randomness.
    pub fn tone(hz: u64, blind: Hash) -> Result<Self, &'static str> {
        if !SOLFEGGIO_HZ.contains(&hz) {
            return Err("quaron tone: pick one of the nine solfeggio tones");
        }
        Self::new(1, TONE, &hz.to_le_bytes(), blind)
    }
    pub fn bioscan(scan: &[u8], blind: Hash) -> Result<Self, &'static str> {
        if scan.len() != SCAN_BYTES {
            return Err("a bioscan is 96 bytes of FACE_MORPH_HEX_V1");
        }
        let mut blank = true;
        for (row, axis) in scan.chunks_exact(8).zip(AXES) {
            let v = f32::from_le_bytes(row[4..].try_into().unwrap());
            if row[..4] != axis || !v.is_finite() || v.abs() > 1.0 {
                return Err("bioscan axes are missing, out of order or out of range");
            }
            blank &= v == 0.0;
        }
        if blank {
            return Err("the bioscan is empty");
        }
        Self::new(2, SCAN, scan, blind)
    }
    fn new(mode: u8, domain: &[u8], value: &[u8], blind: Hash) -> Result<Self, &'static str> {
        if blind == [0; 32] {
            return Err("imprint blind is missing");
        }
        Ok(Self { mode, blind, digest: hash(&[domain, &blind, value]) })
    }
    /// The public commitment.
    pub fn leaf(&self) -> Hash {
        hash(&[LEAF, &[self.mode], &self.blind, &self.digest])
    }
    /// Does this opening hold `hz` as its tone?
    pub fn is_tone(&self, hz: u64) -> bool {
        Self::tone(hz, self.blind).is_ok_and(|o| o == *self)
    }
    pub fn is_bioscan(&self) -> bool {
        self.mode == 2
    }
    pub fn bytes(&self) -> Vec<u8> {
        [&MAGIC[..], &[self.mode], &self.blind, &self.digest].concat()
    }
    pub fn parse(b: &[u8]) -> Result<Self, &'static str> {
        if b.len() != 69 || &b[..4] != MAGIC || !matches!(b[4], 1 | 2) {
            return Err("not an imprint opening");
        }
        Ok(Self { mode: b[4], blind: b[5..37].try_into().unwrap(), digest: b[37..].try_into().unwrap() })
    }
}

/// Love Always, for Uncle Larry and Jacob: the recording's commitment. It
/// covers the decoded sound, so retagging or repacking the FLAC changes
/// nothing. The recording itself stays off the chain.
pub const LOVE_ALWAYS: &str = "6214f1318d1aa0656cfbf519369f8a6f5331d223b605bbde3e44ad445d1c7e62";
/// Commitment to a recording by its FLAC STREAMINFO MD5 and sample count.
pub fn recording(pcm_md5: &[u8; 16], samples: u64) -> Hash {
    hash(&[b"FROSTCHAIN/LOVE_ALWAYS/v1", pcm_md5, &samples.to_be_bytes()])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scan(v: f32) -> Vec<u8> {
        AXES.iter().flat_map(|a| [*a, v.to_le_bytes()].concat()).collect()
    }
    #[test]
    fn love_always() {
        let md5 = hex::decode("0aa38e2d9386dd14401f9dfaf711248f").unwrap().try_into().unwrap();
        assert_eq!(hex::encode(recording(&md5, 35_200_360)), LOVE_ALWAYS);
        assert_ne!(recording(&md5, 35_200_361), recording(&md5, 35_200_360));
    }
    #[test]
    fn one_or_the_other_is_required() {
        for hz in SOLFEGGIO_HZ {
            let o = Opening::tone(hz, [9; 32]).unwrap();
            assert!(o.is_tone(hz) && !o.is_bioscan() && SOLFEGGIO_HZ.iter().filter(|&&t| o.is_tone(t)).count() == 1);
        }
        for hz in [0, 40, 432, 440, 529] {
            assert!(Opening::tone(hz, [9; 32]).is_err());
        }
        assert!(Opening::bioscan(&scan(0.25), [9; 32]).unwrap().is_bioscan());
        let mut swapped = scan(0.25);
        swapped.rotate_left(8);
        for bad in [vec![], scan(0.0), scan(1.5), scan(f32::NAN), scan(0.25)[1..].to_vec(), swapped] {
            assert!(Opening::bioscan(&bad, [9; 32]).is_err());
        }
        assert!(Opening::tone(528, [0; 32]).is_err());
    }
    #[test]
    fn the_leaf_is_blinded_and_the_opening_holds_no_scan() {
        let raw = scan(0.25);
        let (a, b) = (Opening::bioscan(&raw, [1; 32]).unwrap(), Opening::bioscan(&raw, [2; 32]).unwrap());
        assert_ne!(a.leaf(), b.leaf());
        assert_ne!(a.digest, b.digest);
        let kept = a.bytes();
        assert!(!raw.windows(8).any(|w| kept.windows(8).any(|k| k == w)));
        assert!(Opening::parse(&kept).unwrap() == a);
        let mut changed = kept.clone();
        changed[4] = 1;
        assert_ne!(Opening::parse(&changed).unwrap().leaf(), a.leaf());
        for bad in [&kept[1..], &[0; 69]] {
            assert!(Opening::parse(bad).is_err());
        }
    }
}
