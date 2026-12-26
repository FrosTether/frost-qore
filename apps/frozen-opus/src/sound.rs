//! The sound of a hash.
//!
//! Every payment and block has its own 3.84-second tune: 32 beats, one per
//! byte, with a low note for the first half of the byte and a high note for
//! the second. The tune holds the whole hash, so two hashes never share one,
//! and `listen` turns a recording back into the hash, even after Opus.
//!
//! The tune is a picture of the hash, not a lock. Anyone can play any tune.
//! What makes a payment real is the chain, which checks hashes and signatures.
use crate::{opus::RATE, Hash, R};
use std::f64::consts::TAU;

pub const BEAT: usize = RATE * 12 / 100;
pub const LEN: usize = BEAT * 32;

/// White keys of a piano: low notes from C4 to D6, high notes from E6 to F8.
fn hz(high: bool, n: u8) -> f64 {
    const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let n = usize::from(n) + if high { 16 } else { 0 };
    let semitones = SCALE[n % 7] + 12 * (n / 7) as i32 - 9; // from A4
    440.0 * 2f64.powf(f64::from(semitones) / 12.0)
}
fn voices(b: u8) -> [f64; 2] {
    [hz(false, b >> 4), hz(true, b & 15)]
}
pub fn play(h: &Hash) -> Vec<i16> {
    let mut v = Vec::with_capacity(LEN);
    for b in h {
        let [lo, hi] = voices(*b);
        for i in 0..BEAT {
            let t = i as f64 / RATE as f64;
            let rise = (t / 0.005).min(1.0);
            let fall = ((BEAT - i) as f64 / RATE as f64 / 0.01).min(1.0);
            let s = 0.6 * (TAU * lo * t).sin() + 0.4 * (TAU * hi * t).sin();
            v.push((s * rise * fall * (-9.0 * t).exp() * 12_000.0) as i16);
        }
    }
    v
}
/// Strength of one frequency (Goertzel).
fn power(pcm: &[i16], hz: f64) -> f64 {
    let c = 2.0 * (TAU * hz / RATE as f64).cos();
    let (mut a, mut b) = (0.0, 0.0);
    for s in pcm {
        (a, b) = (f64::from(*s) + c * a - b, a);
    }
    a * a + b * b - c * a * b
}
/// Read the hash back from a tune that starts at the first sample.
pub fn listen(pcm: &[i16]) -> R<Hash> {
    if pcm.len() < LEN {
        return Err("the recording is too short".into());
    }
    let mut h = [0; 32];
    for (b, beat) in h.iter_mut().zip(pcm.chunks(BEAT)) {
        let pick = |high| -> R<u8> {
            let mut p: Vec<(f64, u8)> = (0..16).map(|n| (power(beat, hz(high, n)), n)).collect();
            p.sort_by(|a, b| b.0.total_cmp(&a.0));
            if p[0].0 < 1e6 || p[0].0 < 2.0 * p[1].0 {
                return Err("that isn't a clear tune of a hash".into());
            }
            Ok(p[0].1)
        };
        *b = pick(false)? << 4 | pick(true)?;
    }
    Ok(h)
}

/// 16-bit mono WAV.
pub fn wav(pcm: &[i16]) -> Vec<u8> {
    let n = pcm.len() as u32 * 2;
    let mut v = b"RIFF".to_vec();
    v.extend((36 + n).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend([1, 0, 1, 0]); // PCM, one channel
    v.extend((RATE as u32).to_le_bytes());
    v.extend((RATE as u32 * 2).to_le_bytes());
    v.extend([2, 0, 16, 0]);
    v.extend(b"data");
    v.extend(n.to_le_bytes());
    v.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    v
}
/// Reads files made by `wav`.
pub fn unwav(b: &[u8]) -> R<Vec<i16>> {
    let head = wav(&[]);
    if b.len() < 44 || b[8..40] != head[8..40] {
        return Err("expected a 48 kHz, 16-bit mono WAV made by `sound`".into());
    }
    Ok(b[44..]
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect())
}
/// The same tune to look at: one bar per beat, low note down, high note up.
pub fn svg(h: &Hash) -> String {
    let mut s = String::from(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 656 200\"><rect width=\"656\" height=\"200\" fill=\"#0b1020\"/>",
    );
    for (i, b) in h.iter().enumerate() {
        let (lo, hi) = (4 + 5 * (b >> 4) as usize, 4 + 5 * (b & 15) as usize);
        s += &format!(
            "<rect x=\"{}\" y=\"{}\" width=\"12\" height=\"{}\" rx=\"6\" fill=\"hsl({} 80% 65%)\"/>",
            12 + i * 20,
            100 - hi,
            hi + lo,
            170 + (b >> 4) as usize * 9
        );
    }
    s + "</svg>\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tune_holds_its_hash() {
        let mut all = [0; 32];
        for start in 0..8u8 {
            for (i, b) in all.iter_mut().enumerate() {
                *b = start * 32 + i as u8; // every byte value
            }
            assert_eq!(listen(&play(&all)).unwrap(), all);
        }
        let file = wav(&play(&all));
        assert_eq!(listen(&unwav(&file).unwrap()).unwrap(), all);
        assert!(listen(&vec![0; LEN]).is_err());
        assert!(listen(&play(&all)[1..]).is_err());
        assert_ne!(svg(&all), svg(&[0; 32]));
    }
}
