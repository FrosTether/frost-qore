//! The canonical samples and their fingerprint.
//!
//! The waveform is FrostSync v4 from qoin-primitives, unchanged: 48 kHz,
//! stereo, signed 16-bit little-endian, 300 seconds. The container names its
//! three parts:
//!
//! | Part       | Seconds    |                                             |
//! |------------|------------|---------------------------------------------|
//! | Tape A     | 0 to 148   | opens with the 40 Hz tone of the last track |
//! | Tape B     | 148 to 296 |                                             |
//! | Continuity | 296 to 300 | 40 Hz, the same samples in every track      |
//!
//! Consensus hashes the same samples as two halves of 150 seconds. Both cuts
//! are computed here in one pass, so a container can be checked against the
//! commitment in the block header.
use crate::{Hash, R};
use qoin_primitives::{
    hash,
    tape_b::{TrackWave, DURATION_SECS, SAMPLE_RATE, SYNC_SECS},
};
use sha3::{Digest, Sha3_256};

pub const CHANNELS: usize = 2;
pub const BITS: usize = 16;
pub const RATE: usize = SAMPLE_RATE as usize;
pub const SECONDS: u32 = DURATION_SECS;
pub const TAPE_SECS: u32 = 148;
/// Stereo frames in one track.
pub const FRAMES: u64 = SECONDS as u64 * SAMPLE_RATE as u64;
/// Where each part ends, in seconds.
pub const ENDS: [u32; 3] = [TAPE_SECS, 2 * TAPE_SECS, 2 * TAPE_SECS + SYNC_SECS];
/// SHA3-256 of the four-second continuity tone. It is the same in every track,
/// so it shows that a track ends correctly, never which block came before.
pub const CONTINUITY: Hash = [
    0x5f, 0x28, 0x99, 0xa8, 0x31, 0xb1, 0x49, 0xa1, 0xb9, 0x3c, 0xc0, 0xe9, 0xed, 0xe1, 0x62, 0x7c,
    0x95, 0xc1, 0x8a, 0x1f, 0x93, 0xfe, 0x6c, 0xc6, 0x1b, 0x1e, 0xbf, 0xc2, 0x95, 0xab, 0xce, 0x5c,
];
const _: () = assert!(ENDS[2] == SECONDS);

/// One second of interleaved samples.
pub fn second(track: &TrackWave, n: u32) -> Vec<i16> {
    let start = n * SAMPLE_RATE;
    (start..start + SAMPLE_RATE)
        .flat_map(|i| track.frame(i))
        .collect()
}

/// Digests of the canonical samples, cut both ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digests {
    /// Tape A, Tape B, continuity.
    pub parts: [Hash; 3],
    /// The two halves consensus commits to.
    pub halves: [Hash; 2],
}

pub fn digests(seed: &Hash) -> Digests {
    let track = TrackWave::new(seed);
    let mut parts = [(); 3].map(|_| Sha3_256::new());
    let mut halves = [(); 2].map(|_| Sha3_256::new());
    for n in 0..SECONDS {
        let bytes: Vec<u8> = second(&track, n)
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let part = ENDS
            .iter()
            .position(|end| n < *end)
            .expect("inside the track");
        parts[part].update(&bytes);
        halves[usize::from(n >= SECONDS / 2)].update(&bytes);
    }
    Digests {
        parts: parts.map(|h| h.finalize().into()),
        halves: halves.map(|h| h.finalize().into()),
    }
}

/// One hash for the whole track. It covers samples only, never a file header,
/// encoder name or tag.
pub fn fingerprint(profile: u16, parts: &[Hash; 3]) -> Hash {
    hash(&[
        b"FROSTCHAIN/SOUNDFORM/PCM/1",
        &profile.to_le_bytes(),
        &parts[0],
        &parts[1],
        &parts[2],
    ])
}

/// Compares decoded audio with the canonical samples as they arrive, holding
/// one second at a time.
pub struct Exact {
    track: TrackWave,
    now: Vec<i16>,
    next: u32,
    at: usize,
}
impl Exact {
    pub fn new(seed: &Hash) -> Self {
        Self {
            track: TrackWave::new(seed),
            now: vec![],
            next: 0,
            at: 0,
        }
    }
    pub fn push(&mut self, sample: i32) -> R<()> {
        if self.at == self.now.len() {
            if self.next == SECONDS {
                return Err("audio is longer than the Soundform");
            }
            self.now = second(&self.track, self.next);
            (self.next, self.at) = (self.next + 1, 0);
        }
        if i32::from(self.now[self.at]) != sample {
            return Err("audio differs from the Soundform");
        }
        self.at += 1;
        Ok(())
    }
    pub fn finish(self) -> R<()> {
        if self.next == SECONDS && self.at == self.now.len() {
            Ok(())
        } else {
            Err("audio is shorter than the Soundform")
        }
    }
}
