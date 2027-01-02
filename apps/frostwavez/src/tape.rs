//! The sound of one person's round: 148 s of Tape A, 148 s of Tape B, 4 s of key.
//!
//! The tapes are two slits. Tape A carries the round's tone on the left and the
//! tone plus this person's beat on the right. Tape B swaps the ears. Neither
//! side has the beat in it: it only appears when both reach one listener.
//! Every attempt needs a second of each tape, so neither works alone.
use crate::hash;
use qoin_primitives::{
    q_lut::Q_LUT,
    tape_b::{phase_increment_48k, synth_sample_i16, wav_header, SAMPLE_RATE, SOLFEGGIO_HZ},
    Hash,
};
use std::io::{self, Write};

pub const SIDE: u32 = 148;
pub const KEY_SECS: u32 = 4;
pub const TRACK: u32 = 2 * SIDE + KEY_SECS;
/// The 4 s hold 64 hex digits of 62.5 ms each.
const DIGIT: u32 = KEY_SECS * SAMPLE_RATE / 64;

pub const SIGNS: [&str; 12] = [
    "Aries", "Taurus", "Gemini", "Cancer", "Leo", "Virgo", "Libra", "Scorpio", "Sagittarius",
    "Capricorn", "Aquarius", "Pisces",
];
/// The dodecahedron turns one face per block: 12 faces of 5 minutes make an hour.
pub fn face(height: u64) -> usize {
    (height % 12) as usize
}
/// A device is born under the sign its first public key falls on.
pub fn sign_of(birth: &Hash) -> usize {
    let n = u64::from_le_bytes(hash(b"SIGN", &[birth])[..8].try_into().unwrap());
    (n % 12) as usize
}
/// Nine tones for twelve signs: the last three signs share the first three tones.
pub fn tone(sign: usize) -> u64 {
    SOLFEGGIO_HZ[sign % SOLFEGGIO_HZ.len()]
}
/// The ear offset in nanohertz, by the seat's checked share of the work.
pub fn beat(seat: u64) -> u64 {
    match seat {
        0..=8 => 4_000_000_000,
        9..=16 => 7_830_000_000,
        _ => 11_110_000_000,
    }
}

pub struct Tape {
    base: u32,
    shifted: u32,
    flavor: u32,
    phase: [u32; 3],
    heard: Vec<Option<Hash>>,
}
impl Tape {
    /// `round` is the same for everyone in the round. `own` is this device's.
    pub fn new(round: &Hash, own: &Hash, face: usize, sign: usize, seat: u64) -> Self {
        let hz = |n: u64| n * 1_000_000_000;
        let at = |seed: &Hash, i: usize| u32::from_le_bytes(seed[i..i + 4].try_into().unwrap());
        Self {
            base: phase_increment_48k(hz(tone(face))),
            shifted: phase_increment_48k(hz(tone(face)) + beat(seat)),
            flavor: phase_increment_48k(hz(tone(sign))),
            phase: [at(round, 0), at(own, 0), at(own, 4)],
            heard: vec![None; 2 * SIDE as usize],
        }
    }
    /// One stereo sample of the two tapes. The device's own sign is a quiet voice under the beat.
    fn frame(&self, n: u32) -> [i16; 2] {
        let play = |i: usize, inc: u32| {
            i32::from(synth_sample_i16(self.phase[i].wrapping_add(n.wrapping_mul(inc)), &Q_LUT))
        };
        let round = play(0, self.base) as i16;
        let own = ((3 * play(1, self.shifted) + play(2, self.flavor)) / 4) as i16;
        if n < SIDE * SAMPLE_RATE { [round, own] } else { [own, round] }
    }
    fn write_second(&self, s: u32, mut out: impl Write) -> io::Result<()> {
        let mut pcm = Vec::with_capacity(SAMPLE_RATE as usize * 4);
        for n in s * SAMPLE_RATE..(s + 1) * SAMPLE_RATE {
            for x in self.frame(n) {
                pcm.extend_from_slice(&x.to_le_bytes());
            }
        }
        out.write_all(&pcm)
    }
    fn second(&mut self, s: u32) -> Hash {
        if let Some(h) = self.heard[s as usize] {
            return h;
        }
        let mut pcm = Vec::new();
        self.write_second(s, &mut pcm).expect("memory");
        let h = hash(b"SECOND", &[&pcm]);
        self.heard[s as usize] = Some(h);
        h
    }
    /// All of Tape A. This is what rotates the person's key.
    pub fn side_a(&mut self) -> Hash {
        let all: Vec<u8> = (0..SIDE).flat_map(|s| self.second(s)).collect();
        hash(b"TAPE-A", &[&all])
    }
    /// Both slits at once: the attempt picks a second of each tape.
    pub fn both(&mut self, attempt: &Hash) -> Vec<u8> {
        let pick = |i: usize| u32::from_le_bytes(attempt[i..i + 4].try_into().unwrap()) % SIDE;
        let (a, b) = (self.second(pick(0)), self.second(SIDE + pick(4)));
        [&attempt[..], &a, &b].concat()
    }
    /// The five minutes as a WAV. Its last 4 s play the next public lock.
    pub fn write_wav(&self, next: &Hash, mut out: impl Write) -> io::Result<()> {
        out.write_all(&wav_header(TRACK).expect("five minutes"))?;
        for s in 0..2 * SIDE {
            self.write_second(s, &mut out)?;
        }
        let mut pcm = Vec::with_capacity((KEY_SECS * SAMPLE_RATE * 4) as usize);
        for n in 0..KEY_SECS * SAMPLE_RATE {
            let byte = next[(n / DIGIT / 2) as usize];
            let digit = if n / DIGIT % 2 == 0 { byte >> 4 } else { byte & 15 };
            let x = synth_sample_i16((n % DIGIT).wrapping_mul(digit_inc(digit)), &Q_LUT).to_le_bytes();
            pcm.extend_from_slice(&[x[0], x[1], x[0], x[1]]);
        }
        out.write_all(&pcm)
    }
}
/// Digits play 640 Hz to 3040 Hz, 160 Hz apart, so each has a whole number of waves.
fn digit_inc(digit: u8) -> u32 {
    phase_increment_48k((640 + 160 * u64::from(digit)) * 1_000_000_000)
}
/// Read the lock back from the last 4 s of a track.
pub fn hear_key(wav: &[u8]) -> Option<Hash> {
    let size = (KEY_SECS * SAMPLE_RATE * 4) as usize;
    if wav.len() != 44 + (TRACK * SAMPLE_RATE * 4) as usize {
        return None;
    }
    let digits: Vec<u8> = wav[wav.len() - size..]
        .chunks_exact(DIGIT as usize * 4)
        .map(|block| {
            let strength = |d: u8| {
                let (mut re, mut im) = (0f64, 0f64);
                for (n, f) in block.chunks_exact(4).enumerate() {
                    let x = f64::from(i16::from_le_bytes([f[0], f[1]]));
                    let turn = (640 + 160 * u32::from(d)) as f64 * n as f64 / f64::from(SAMPLE_RATE);
                    let (sin, cos) = (turn * std::f64::consts::TAU).sin_cos();
                    re += x * cos;
                    im += x * sin;
                }
                re * re + im * im
            };
            let all: Vec<f64> = (0..16).map(strength).collect();
            let best = (0..16).max_by(|&a, &b| all[a].total_cmp(&all[b])).unwrap();
            // A digit must hold most of the sound, or this isn't a key.
            let clear = all[best] > 1e9 && all[best] > 2.0 * (all.iter().sum::<f64>() - all[best]);
            if clear { best as u8 } else { 255 }
        })
        .collect();
    if digits.contains(&255) {
        return None;
    }
    let bytes: Vec<u8> = digits.chunks_exact(2).map(|d| d[0] << 4 | d[1]).collect();
    bytes.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_wheel_turns_once_an_hour() {
        assert_eq!((face(0), face(11), face(12), face(25)), (0, 11, 0, 1));
        assert_eq!(12 * TRACK, 3600);
        assert_eq!((SIDE, SIDE, KEY_SECS), (148, 148, 4));
        assert!((0..12).all(|s| SOLFEGGIO_HZ.contains(&tone(s))));
        let signs: std::collections::BTreeSet<_> = (0..200u8).map(|b| sign_of(&[b; 32])).collect();
        assert_eq!(signs.len(), 12);
    }
    #[test]
    fn same_tone_for_everyone_and_a_side_of_your_own() {
        let (a, b) = (Tape::new(&[1; 32], &[2; 32], 0, 3, 42), Tape::new(&[1; 32], &[3; 32], 0, 3, 42));
        let ear = |t: &Tape, from: u32, ear: usize| -> Vec<i16> {
            (from * SAMPLE_RATE..from * SAMPLE_RATE + 500).map(|n| t.frame(n)[ear]).collect()
        };
        // Tape A: the left ear is the round's, sample for sample. The right is the device's own.
        assert_eq!(ear(&a, 10, 0), ear(&b, 10, 0));
        assert_ne!(ear(&a, 10, 1), ear(&b, 10, 1));
        // Tape B swaps the ears.
        assert_eq!(ear(&a, SIDE + 10, 1), ear(&b, SIDE + 10, 1));
        assert_ne!(ear(&a, SIDE + 10, 0), ear(&b, SIDE + 10, 0));
        // Another round, or another sign on the same device, is another tape.
        assert_ne!(ear(&a, 10, 0), ear(&Tape::new(&[9; 32], &[2; 32], 0, 3, 42), 10, 0));
        assert_ne!(ear(&a, 10, 1), ear(&Tape::new(&[1; 32], &[2; 32], 0, 4, 42), 10, 1));
        assert_ne!(ear(&a, 10, 1), ear(&Tape::new(&[1; 32], &[2; 32], 0, 3, 4), 10, 1));
        assert_eq!([4, 8, 15, 16, 23, 42].map(|s| beat(s) / 10_000_000), [400, 400, 783, 783, 1111, 1111]);
    }
    #[test]
    fn both_slits_count() {
        let mut t = Tape::new(&[1; 32], &[2; 32], 0, 3, 42);
        let x = t.both(&[9; 32]);
        assert_eq!(x.len(), 96);
        assert_ne!(x[32..64], x[64..]);
        assert_eq!(x, Tape::new(&[1; 32], &[2; 32], 0, 3, 42).both(&[9; 32]));
        let other = Tape::new(&[1; 32], &[3; 32], 0, 3, 42).both(&[9; 32]);
        assert!(x[32..64] != other[32..64] && x[64..] != other[64..]);
    }
    #[test]
    fn the_last_four_seconds_say_the_next_key() {
        let key = hash(b"TEST", &[b"next"]);
        let mut wav = Vec::new();
        Tape::new(&[1; 32], &[2; 32], 0, 3, 42).write_wav(&key, &mut wav).unwrap();
        assert_eq!(hear_key(&wav), Some(key));
        let end = wav.len() - 44;
        wav[end..].fill(0);
        assert_eq!(hear_key(&wav[..end]), None);
        let quiet = wav.len() - (KEY_SECS * SAMPLE_RATE * 4) as usize;
        wav[quiet..].fill(0);
        assert_eq!(hear_key(&wav), None);
    }
}
