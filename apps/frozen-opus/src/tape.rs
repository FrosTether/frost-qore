//! The sound of a mining round: frost-qore's Tape B.
//!
//! The parent block picks one of nine solfeggio tones, the same for everyone.
//! It plays on the left. The miner's own lock and identity pick the phases and
//! the late beat of the right side, so what you hear between the ears is the
//! difference between the round's tone and this miner's. The body ends at
//! second 296. Side A is seconds 4 to 150 and side B is 150 to 296, 146 each.
//!
//! Every proof of work covers one second of each side, picked by the attempt
//! itself. The tape is made from public data, so it proves nothing about time
//! passing and keeps no secret. RandomX still does the securing.
use crate::{hash, Hash, R};
use qoin_primitives::tape_b::{self, TrackWave, DURATION_SECS, SAMPLE_RATE, SYNC_SECS};
use sha3::{Digest, Sha3_256};

pub const SIDE: u32 = DURATION_SECS / 2 - SYNC_SECS;
/// Second 296, where the tone stops and the closing sync begins.
pub const END: u32 = DURATION_SECS - SYNC_SECS;

pub fn seed(prev: &Hash, miner: &Hash, by: &Hash) -> Hash {
    let mut s = hash(&[b"FROZEN-OPUS/TAPE/1", prev, miner, by]);
    s[..8].copy_from_slice(&hash(&[b"FROZEN-OPUS/TONE/1", prev])[..8]);
    s
}

/// One tape. Remembers the seconds it has already played.
pub struct Tape {
    seed: Hash,
    track: TrackWave,
    heard: Vec<Option<Hash>>,
}
impl Tape {
    pub fn new(seed: Hash) -> Self {
        Self {
            seed,
            track: TrackWave::new(&seed),
            heard: vec![None; DURATION_SECS as usize],
        }
    }
    pub fn seed(&self) -> &Hash {
        &self.seed
    }
    /// The round's tone and the beat at this second, in Hz.
    pub fn tone(&self, second: u32) -> (f64, f64) {
        let (l, r) = self.track.frequencies(second);
        (l as f64 / 1e9, (r - l) as f64 / 1e9)
    }
    fn second(&mut self, s: u32) -> Hash {
        *self.heard[s as usize].get_or_insert_with(|| {
            let mut pcm = Vec::with_capacity(SAMPLE_RATE as usize * 4);
            for n in s * SAMPLE_RATE..(s + 1) * SAMPLE_RATE {
                for x in self.track.frame(n) {
                    pcm.extend_from_slice(&x.to_le_bytes());
                }
            }
            Sha3_256::digest(&pcm).into()
        })
    }
    /// Join one second of side A and one of side B to an attempt.
    pub fn join(&mut self, attempt: &[u8]) -> Vec<u8> {
        let pick = hash(&[b"FROZEN-OPUS/SIDES/1", attempt]);
        let at = |i: usize| u32::from_le_bytes(pick[i..i + 4].try_into().unwrap()) % SIDE;
        let a = self.second(SYNC_SECS + at(0));
        let b = self.second(DURATION_SECS / 2 + at(4));
        [attempt, &a, &b].concat()
    }
    /// The whole five minutes as a stereo WAV (58 MB).
    pub fn write_wav(&self, out: impl std::io::Write) -> R<()> {
        tape_b::write_wav(out, &self.seed, DURATION_SECS).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_tone_per_round_and_a_side_per_miner() {
        let tape = |prev: u8, miner: u8| Tape::new(seed(&[prev; 32], &[miner; 32], &[7; 32]));
        let (mut a, mut b) = (tape(1, 1), tape(1, 2));
        assert_eq!(a.tone(20).0, b.tone(20).0, "everyone hears the same tone");
        assert_ne!(a.second(20), b.second(20), "but each miner's tape differs");
        let tones: std::collections::BTreeSet<u64> =
            (0..100).map(|p| tape(p, 1).tone(20).0 as u64).collect();
        assert_eq!(tones.len(), 9);
        assert!([10.1, 11.11].contains(&a.tone(END - 1).1));
        assert_eq!(a.tone(END), (40.0, 0.0), "the tone ends at second 296");
        // Our seconds are the canonical waveform's.
        struct Skip(usize, Sha3_256);
        impl std::io::Write for Skip {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                let n = SAMPLE_RATE as usize * 4;
                let start = 44 + 200 * n;
                let (from, to) = (self.0.max(start), (self.0 + b.len()).min(start + n));
                if from < to {
                    self.1.update(&b[from - self.0..to - self.0]);
                }
                self.0 += b.len();
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut s = Skip(0, Sha3_256::new());
        a.write_wav(&mut s).unwrap();
        assert_eq!(Hash::from(s.1.finalize()), a.second(200));
    }
    #[test]
    fn both_sides_count() {
        let mut t = Tape::new([3; 32]);
        let one = t.join(b"attempt");
        assert_eq!(one, Tape::new([3; 32]).join(b"attempt"));
        assert_eq!(one.len(), 7 + 64);
        assert_ne!(one[7..39], one[39..]);
        assert_ne!(one, Tape::new([4; 32]).join(b"attempt"));
    }
}
