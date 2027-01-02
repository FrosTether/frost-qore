use sha3::{Digest, Sha3_256};

pub const SAMPLE_RATE: u32 = 48_000;
pub const DURATION_SECS: u32 = 300;
pub const AMPLITUDE_SCALE: i32 = 24_576;
pub const SOLFEGGIO_HZ: [u64; 9] = [174, 285, 396, 417, 528, 639, 741, 852, 963];
pub const EXP_OFFSETS_NHZ: [u64; 4] = [
    4_000_000_000,
    7_830_000_000,
    10_100_000_000,
    11_110_000_000,
];
pub const SYNC_SECS: u32 = 4;
pub const SYNC_HZ: u32 = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapeBParams {
    pub f_l_nhz: u64,
    pub f_r_nhz: u64,
    pub phase0_l: u32,
    pub phase0_r: u32,
    pub inc_l: u32,
    pub inc_r: u32,
}

pub fn phase_increment_48k(f_nhz: u64) -> u32 {
    let num: u128 = (f_nhz as u128) * (1u128 << 32) + 24_000_000_000_000u128;
    (num / 48_000_000_000_000u128) as u32
}

/// Tones a genesis charter may name: the nine solfeggio tones and no other.
/// A block that plays anything else is a quaron block and is refused.
pub const CHARTER_HZ: [u64; 9] = SOLFEGGIO_HZ;

/// Eight bytes that name a carrier outright, such as `TONE0528`.
fn tone_mark(hz: u64) -> [u8; 8] {
    format!("TONE{hz:04}").into_bytes().try_into().expect("four-digit tone")
}
/// Make a wave seed play `hz`, one of CHARTER_HZ. Used by a charter chain's
/// first block only. The other 24 bytes still come from the block.
pub fn name_tone(seed: &mut Hash, hz: u64) {
    seed[..8].copy_from_slice(&tone_mark(hz));
}
/// The carrier a seed plays: the tone it names, otherwise one of the nine. A
/// hash names a tone by accident about once in 2^61 seeds.
pub fn carrier_hz(seed: &Hash) -> u64 {
    if seed.starts_with(b"TONE") {
        if let Some(&hz) = CHARTER_HZ.iter().find(|&&hz| seed[..8] == tone_mark(hz)) {
            return hz;
        }
    }
    SOLFEGGIO_HZ[(u64::from_le_bytes(seed[0..8].try_into().unwrap()) % 9) as usize]
}

pub fn derive_params(block_id: &[u8; 32]) -> TapeBParams {
    let f_l_nhz = carrier_hz(block_id) * 1_000_000_000;
    let f_r_nhz = f_l_nhz + EXP_OFFSETS_NHZ[0];
    let phase0_l = u32::from_le_bytes(block_id[16..20].try_into().unwrap());
    let phase0_r = u32::from_le_bytes(block_id[20..24].try_into().unwrap());
    TapeBParams {
        f_l_nhz,
        f_r_nhz,
        phase0_l,
        phase0_r,
        inc_l: phase_increment_48k(f_l_nhz),
        inc_r: phase_increment_48k(f_r_nhz),
    }
}

#[inline]
pub fn synth_sample_i16(phase: u32, q_lut: &[u16; 1025]) -> i16 {
    let quadrant = (phase >> 30) & 3;
    let mut pos = phase & 0x3FFF_FFFF;
    if quadrant == 1 || quadrant == 3 {
        pos = 0x4000_0000 - pos;
    }
    let idx = (pos >> 20) as usize;
    let frac = (pos & 0x000F_FFFF) as i64;
    let val: i64 = if idx >= 1024 {
        q_lut[1024] as i64
    } else {
        let y0 = q_lut[idx] as i64;
        let y1 = q_lut[idx + 1] as i64;
        y0 + (((y1 - y0) * frac) >> 20)
    };
    let signed = if quadrant >= 2 { -val } else { val };
    ((signed * AMPLITUDE_SCALE as i64) >> 15) as i16
}

pub fn tape_b_record_id(
    tape_a_block_id: &[u8; 32],
    prev_tape_b_id: &[u8; 32],
    params: &TapeBParams,
    pcm_1s_sha3_256: &[u8; 32],
) -> ([u8; 132], [u8; 32]) {
    let mut rec = [0u8; 132];
    rec[0..2].copy_from_slice(&1u16.to_le_bytes());
    rec[2..4].copy_from_slice(&1u16.to_le_bytes());
    rec[4..8].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    rec[8..12].copy_from_slice(&DURATION_SECS.to_le_bytes());
    rec[12..44].copy_from_slice(tape_a_block_id);
    rec[44..76].copy_from_slice(prev_tape_b_id);
    rec[76..84].copy_from_slice(&params.f_l_nhz.to_le_bytes());
    rec[84..92].copy_from_slice(&params.f_r_nhz.to_le_bytes());
    rec[92..96].copy_from_slice(&params.phase0_l.to_le_bytes());
    rec[96..100].copy_from_slice(&params.phase0_r.to_le_bytes());
    rec[100..132].copy_from_slice(pcm_1s_sha3_256);
    let mut hasher = Sha3_256::new();
    hasher.update(b"WAVENOTE_TAPE_B_REC_V2");
    hasher.update(rec);
    (rec, hasher.finalize().into())
}

use crate::{q_lut::Q_LUT, Hash};
use std::io::{self, Write};
pub fn wav_header(seconds: u32) -> Option<[u8; 44]> {
    if !matches!(seconds, 1 | DURATION_SECS) {
        return None;
    }
    let mut h = [0; 44];
    let size = seconds * SAMPLE_RATE * 4;
    h[..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + size).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..24].copy_from_slice(&[1, 0, 2, 0]);
    h[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(4 * SAMPLE_RATE).to_le_bytes());
    h[32..36].copy_from_slice(&[4, 0, 16, 0]);
    h[36..40].copy_from_slice(b"data");
    h[40..].copy_from_slice(&size.to_le_bytes());
    Some(h)
}
pub fn write_pcm(out: impl Write, id: &Hash, seconds: u32) -> io::Result<()> {
    if !matches!(seconds, 1 | DURATION_SECS) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    write_range(out, id, 0, seconds)
}
/// Canonical v4 track: exact 40 Hz, 1200 frames per period, both boundaries.
pub struct TrackWave {
    params: TapeBParams,
    theta_inc: u32,
    alpha_inc: u32,
    alpha_offset_nhz: u64,
}
impl TrackWave {
    pub fn new(seed: &Hash) -> Self {
        let params = derive_params(seed);
        let alpha_offset_nhz = EXP_OFFSETS_NHZ[2 + usize::from(seed[24] & 1)];
        Self {
            theta_inc: phase_increment_48k(params.f_l_nhz + EXP_OFFSETS_NHZ[1]),
            alpha_inc: phase_increment_48k(params.f_l_nhz + alpha_offset_nhz),
            params,
            alpha_offset_nhz,
        }
    }
    pub fn frequencies(&self, second: u32) -> (u64, u64) {
        if !(SYNC_SECS..DURATION_SECS - SYNC_SECS).contains(&second) {
            return (40_000_000_000, 40_000_000_000);
        }
        let left = self.params.f_l_nhz;
        let offset = if second < 77 {
            EXP_OFFSETS_NHZ[0]
        } else if second < 150 {
            EXP_OFFSETS_NHZ[1]
        } else {
            self.alpha_offset_nhz
        };
        (left, left + offset)
    }
    pub fn frame(&self, n: u32) -> [i16; 2] {
        if n < SYNC_SECS * SAMPLE_RATE || n >= (DURATION_SECS - SYNC_SECS) * SAMPLE_RATE {
            let period = SAMPLE_RATE / SYNC_HZ;
            let phase = (((u64::from(n % period)) << 32) / u64::from(period)) as u32;
            let s = synth_sample_i16(phase, &Q_LUT);
            return [s, s];
        }
        let t = n - SYNC_SECS * SAMPLE_RATE;
        let stage = 73 * SAMPLE_RATE;
        let a = t.min(stage);
        let b = t.saturating_sub(stage).min(stage);
        let c = t.saturating_sub(2 * stage);
        let l = self.params.phase0_l.wrapping_add(t.wrapping_mul(self.params.inc_l));
        let r = self.params.phase0_r
            .wrapping_add(a.wrapping_mul(self.params.inc_r))
            .wrapping_add(b.wrapping_mul(self.theta_inc))
            .wrapping_add(c.wrapping_mul(self.alpha_inc));
        [synth_sample_i16(l, &Q_LUT), synth_sample_i16(r, &Q_LUT)]
    }
}
fn write_range(mut out: impl Write, id: &Hash, offset: u32, seconds: u32) -> io::Result<()> {
    let track = TrackWave::new(id);
    let mut n = offset * SAMPLE_RATE;
    let mut buf = [0; 3840];
    for _ in 0..seconds * 50 {
        for frame in buf.chunks_exact_mut(4) {
            let [l, r] = track.frame(n);
            frame[..2].copy_from_slice(&l.to_le_bytes());
            frame[2..].copy_from_slice(&r.to_le_bytes());
            n += 1;
        }
        out.write_all(&buf)?;
    }
    Ok(())
}
pub fn write_wav(mut out: impl Write, id: &Hash, seconds: u32) -> io::Result<()> {
    out.write_all(&wav_header(seconds).ok_or(io::ErrorKind::InvalidInput)?)?;
    write_pcm(out, id, seconds)
}
/// Digest of the whole canonical waveform: the same Part A and Part B digests
/// that block settlement checks, bound under one domain. Record version 1
/// hashed only the first second, which is the shared 40 Hz sync, so it was
/// identical for every seed.
pub fn pcm_digest(id: &Hash) -> Hash {
    crate::hash(&[
        b"WAVENOTE_TAPE_B_PCM_V2",
        &WaveHalf::full(*id, false),
        &WaveHalf::full(*id, true),
    ])
}
pub const RECORD_VERSION: u16 = 2;
pub fn record(id: &Hash, prev: &Hash) -> ([u8; 132], Hash) {
    let (mut rec, _) = tape_b_record_id(id, prev, &derive_params(id), &pcm_digest(id));
    rec[0..2].copy_from_slice(&RECORD_VERSION.to_le_bytes());
    let mut hasher = Sha3_256::new();
    hasher.update(b"WAVENOTE_TAPE_B_REC_V3");
    hasher.update(rec);
    (rec, hasher.finalize().into())
}
pub fn validate_record(bytes: &[u8], id: &Hash, prev: &Hash) -> Option<Hash> {
    if bytes.len() != 132 {
        return None;
    }
    let (wanted, digest) = record(id, prev);
    (bytes == wanted).then_some(digest)
}

/// Incrementally hash exactly half of the canonical 48 kHz stereo waveform.
pub struct WaveHalf {
    seed: Hash,
    offset: u32,
    count: u32,
    digest: Sha3_256,
}
impl WaveHalf {
    pub fn new(seed: Hash, second: bool) -> Self {
        Self {
            seed,
            offset: if second { 150 } else { 0 },
            count: 0,
            digest: Sha3_256::new(),
        }
    }
    pub fn second(&mut self) {
        assert!(self.count < 150);
        write_range(&mut self.digest, &self.seed, self.offset + self.count, 1)
            .expect("digest writer");
        self.count += 1;
    }
    pub fn finish(self) -> Hash {
        assert_eq!(self.count, 150);
        self.digest.finalize().into()
    }
    pub fn full(seed: Hash, second: bool) -> Hash {
        let mut wave = Self::new(seed, second);
        for _ in 0..150 {
            wave.second()
        }
        wave.finish()
    }
}
