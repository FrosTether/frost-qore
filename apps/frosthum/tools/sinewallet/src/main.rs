//! sinewallet: FrostQoin wallets that are four seconds of sine tones (SINE4 v3).
//!
//!   sinewallet new HZ KEY.wav              make a key under the solfeggio HZ (174..963), lock it with a new 25-word phrase
//!   sinewallet address KEY.wav             print the address (asks for the phrase)
//!   sinewallet public KEY.wav ADDR.wav     write the shareable address sound (asks for the phrase)
//!   sinewallet read-address SOUND.wav      print the address an address sound carries
//!   sinewallet song SONG.wav KEY.wav OUT.wav   add the locked key to the end of a song, for a song backup
//!
//! Keys are ML-DSA-87 (FIPS 204, NIST level 5), FrostQore suite number 0x0104.
//! The sound holds the key locked with the phrase (Argon2id, then XOR), never the key itself.
//! Write the phrase down and keep it private. The sound and the phrase together spend the coins.
//! Format: apps/frosthum/docs/SINE4.md.
use argon2::{Algorithm, Argon2, Params, Version};
use fips204::{ml_dsa_87, traits::*};
use rand_core::{OsRng, RngCore};
use sha3::{Digest, Sha3_256};
use std::{f64::consts::PI, fs, io::Write, os::unix::fs::OpenOptionsExt, path::Path, process::exit};
use zeroize::Zeroizing;

const RATE: u32 = 48_000;
const SECONDS: f64 = 4.0;
const BEAT: f64 = 40.0;
const SLOT: f64 = 0.09;
const TONE: f64 = 0.07;
const RAMP: f64 = 0.005;
const PRE_END: f64 = 0.25;
const DATA_START: f64 = 0.3;
const AMP: f64 = 0.27;
const BANDS: [f64; 3] = [1000.0, 3000.0, 5000.0];
const SUITE: u16 = 0x0104;
const WORDS_JS: &str = include_str!("../../../web/vendor/words.js");

const SOLFEGGIO: [f64; 9] = [174.0, 285.0, 396.0, 417.0, 528.0, 639.0, 741.0, 852.0, 963.0];

#[derive(Clone, Copy)]
enum Kind { Key, Address }
impl Kind {
    fn domain(self) -> &'static [u8] { match self { Kind::Key => b"MQOIN_SINE4_KEY_V3", Kind::Address => b"MQOIN_SINE4_ADDR_V3" } }
    fn bytes(self) -> usize { match self { Kind::Key => 53, Kind::Address => 33 } }
    fn slots(self) -> usize { ((self.bytes() + 4) * 2).div_ceil(3) }
}

type R<T> = Result<T, String>;

fn sha3(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha3_256::new();
    for p in parts { h.update(p); }
    h.finalize().into()
}
fn check(kind: Kind, body: &[u8]) -> [u8; 4] { sha3(&[kind.domain(), body])[..4].try_into().unwrap() }

fn words() -> Vec<&'static str> {
    let a = WORDS_JS.find("= \"").unwrap() + 3;
    let b = a + WORDS_JS[a..].find('"').unwrap();
    WORDS_JS[a..b].split(' ').collect()
}
fn check_word(w24: &[&str]) -> &'static str {
    let h = sha3(&[format!("MQOIN_PHRASE_V1:{}", w24.join(" ")).as_bytes()]);
    words()[(((h[0] as usize) << 8) | h[1] as usize) & 2047]
}
fn new_phrase() -> Zeroizing<String> {
    let list = words();
    let mut r = [0u8; 48];
    OsRng.fill_bytes(&mut r);
    let w: Vec<&str> = r.chunks(2).map(|c| list[(u16::from_le_bytes([c[0], c[1]]) & 2047) as usize]).collect();
    Zeroizing::new(format!("{} {}", w.join(" "), check_word(&w)))
}
fn normalize(p: &str) -> R<Zeroizing<String>> {
    let lower = Zeroizing::new(p.to_lowercase());
    let w: Vec<&str> = lower.split_whitespace().collect();
    if w.len() != 25 { return Err(format!("the phrase has {} words; it needs all 25", w.len())); }
    let list = words();
    if let Some(bad) = w.iter().find(|x| !list.contains(x)) { return Err(format!("\"{bad}\" is not one of the phrase words")); }
    if check_word(&w[..24]) != w[24] { return Err("the phrase has a typo: its last word does not match the other 24".into()); }
    Ok(Zeroizing::new(w.join(" ")))
}
fn stretch(phrase: &str, salt: &[u8]) -> R<Zeroizing<[u8; 64]>> {
    let mut k = Zeroizing::new([0u8; 64]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(65536, 3, 1, Some(64)).unwrap())
        .hash_password_into(normalize(phrase)?.as_bytes(), salt, &mut *k).map_err(|_| "KDF")?;
    Ok(k)
}
fn lock_seed(seed: &[u8; 32], phrase: &str, tone: u8) -> R<[u8; 53]> {
    if tone as usize >= SOLFEGGIO.len() { return Err("pick a solfeggio tone".into()); }
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let k = stretch(phrase, &salt)?;
    let locked: Vec<u8> = seed.iter().zip(k.iter()).map(|(a, b)| a ^ b).collect();
    let tag = sha3(&[&k[32..], &[tone], &salt, &locked]);
    let mut out = [0u8; 53];
    out[0] = tone;
    out[1..17].copy_from_slice(&salt); out[17..49].copy_from_slice(&locked); out[49..].copy_from_slice(&tag[..4]);
    Ok(out)
}
fn unlock_seed(body: &[u8], phrase: &str) -> R<Zeroizing<[u8; 32]>> {
    let k = stretch(phrase, &body[1..17])?;
    if sha3(&[&k[32..], &body[..1], &body[1..17], &body[17..49]])[..4] != body[49..53] { return Err("that phrase does not unlock this wallet".into()); }
    let mut seed = Zeroizing::new([0u8; 32]);
    for i in 0..32 { seed[i] = body[17 + i] ^ k[i]; }
    Ok(seed)
}

fn render(kind: Kind, body: &[u8], rate: u32) -> (Vec<f64>, Vec<f64>) {
    let rate = rate as f64;
    let n = (rate * SECONDS).round() as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    let mut tone = |start: f64, len: f64, freqs: &[f64]| {
        let (s0, m, ramp) = ((start * rate).round() as usize, (len * rate).round() as usize, (RAMP * rate).round());
        for i in 0..m {
            let env = (i as f64 / ramp).min((m - 1 - i) as f64 / ramp).min(1.0);
            let t = i as f64 / rate;
            let (mut a, mut b) = (0.0, 0.0);
            for f in freqs { a += (2.0 * PI * f * t).sin(); b += (2.0 * PI * (f + BEAT) * t).sin(); }
            l[s0 + i] = AMP * env * a;
            r[s0 + i] = AMP * env * b;
        }
    };
    tone(0.0, PRE_END, &[SOLFEGGIO[body[0] as usize]]);
    let all: Vec<u8> = body.iter().copied().chain(check(kind, body)).collect();
    let ns: Vec<u8> = all.iter().flat_map(|b| [b >> 4, b & 15]).collect();
    for k in 0..kind.slots() {
        let f: Vec<f64> = (0..3).map(|j| BANDS[j] + 100.0 * *ns.get(3 * k + j).unwrap_or(&0) as f64).collect();
        tone(DATA_START + k as f64 * SLOT, TONE, &f);
    }
    (l, r)
}

fn power(x: &[f64], from: usize, to: usize, freq: f64, rate: f64) -> f64 {
    let c = 2.0 * (2.0 * PI * freq / rate).cos();
    let (mut s1, mut s2) = (0.0, 0.0);
    for v in &x[from..to] { let s = v + c * s1 - s2; s2 = s1; s1 = s; }
    s1 * s1 + s2 * s2 - c * s1 * s2
}

fn decode_at(kind: Kind, x: &[f64], o: usize, rate: f64) -> Option<Vec<u8>> {
    let mut ns = Vec::new();
    for k in 0..kind.slots() {
        let a = o + ((DATA_START + k as f64 * SLOT + 0.01) * rate).round() as usize;
        let b = o + ((DATA_START + k as f64 * SLOT + 0.06) * rate).round() as usize;
        if b > x.len() { return None; }
        for base in BANDS {
            ns.push((0..16u8).max_by(|&p, &q| power(x, a, b, base + 100.0 * p as f64, rate)
                .total_cmp(&power(x, a, b, base + 100.0 * q as f64, rate))).unwrap());
        }
    }
    let len = kind.bytes() + 4;
    let bytes: Vec<u8> = (0..len).map(|i| (ns[2 * i] << 4) | ns[2 * i + 1]).collect();
    let body = bytes[..kind.bytes()].to_vec();
    (check(kind, &body) == bytes[kind.bytes()..] && (body[0] as usize) < SOLFEGGIO.len()).then_some(body)
}

fn decode(kind: Kind, x: &[f64], rate: u32) -> R<Vec<u8>> {
    let rate = rate as f64;
    if (x.len() as f64) < (SECONDS - 0.3) * rate { return Err("the sound is shorter than 4 seconds".into()); }
    if let Some(p) = decode_at(kind, x, 0, rate) { return Ok(p); }
    let mut sq = vec![0.0; x.len() + 1];
    for i in 0..x.len() { sq[i + 1] = sq[i] + x[i] * x[i]; }
    let (a0, a1, step) = ((0.03 * rate).round() as usize, (0.22 * rate).round() as usize, (0.01 * rate).round() as usize);
    let mut scores = Vec::new();
    let mut o = 0;
    while o + a1 <= x.len() {
        let e = sq[o + a1] - sq[o + a0];
        if e > 1e-9 {
            let best = SOLFEGGIO.iter().map(|&f| power(x, o + a0, o + a1, f, rate)).fold(0.0, f64::max);
            scores.push((best / (e * (a1 - a0) as f64), o));
        }
        o += step;
    }
    scores.sort_by(|p, q| q.0.total_cmp(&p.0));
    let ms = (0.001 * rate).round() as usize;
    for &(_, o0) in scores.iter().take(8) {
        for d in 0..=25 {
            for o in [o0 + d * ms, o0.wrapping_sub(d * ms)] {
                if o < x.len() { if let Some(p) = decode_at(kind, x, o, rate) { return Ok(p); } }
            }
        }
    }
    Err(match kind {
        Kind::Key => "no mQoin wallet found in this sound (wrong file, or it was cut off or damaged)",
        Kind::Address => "no mQoin address found in this sound",
    }.into())
}

fn write_wav(path: &Path, sound: &(Vec<f64>, Vec<f64>)) -> R<()> { write_wav_rate(path, sound, RATE) }

fn write_wav_rate(path: &Path, (l, r): &(Vec<f64>, Vec<f64>), rate: u32) -> R<()> {
    let n = l.len() as u32;
    let mut b = Vec::with_capacity(44 + 4 * n as usize);
    b.extend_from_slice(b"RIFF"); b.extend((36 + 4 * n).to_le_bytes()); b.extend_from_slice(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(2u16.to_le_bytes());
    b.extend(rate.to_le_bytes()); b.extend((rate * 4).to_le_bytes()); b.extend(4u16.to_le_bytes());
    b.extend(16u16.to_le_bytes()); b.extend_from_slice(b"data"); b.extend((4 * n).to_le_bytes());
    let q = |v: f64| ((v * 32767.0).round().clamp(-32767.0, 32767.0) as i16).to_le_bytes();
    for i in 0..n as usize { b.extend(q(l[i])); b.extend(q(r[i])); }
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(&b).and_then(|_| f.sync_all()).map_err(|e| e.to_string())
}

fn read_wav(path: &Path) -> R<(Vec<f64>, u32)> {
    let (l, _, rate) = read_wav_stereo(path)?;
    Ok((l, rate))
}

fn read_wav_stereo(path: &Path) -> R<(Vec<f64>, Vec<f64>, u32)> {
    let b = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" { return Err("not a WAV file".into()); }
    let (mut o, mut fmt) = (12usize, None);
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    while o + 8 <= b.len() {
        let (id, size, body) = (&b[o..o + 4], u32_at(o + 4) as usize, o + 8);
        if id == b"fmt " && body + 16 <= b.len() {
            let mut format = u16_at(body);
            if format == 0xfffe && size >= 26 { format = u16_at(body + 24); }
            fmt = Some((format, u16_at(body + 2) as usize, u32_at(body + 4), u16_at(body + 14)));
        } else if id == b"data" {
            let (format, ch, rate, bits) = fmt.ok_or("WAV data before format")?;
            let frame = ch * bits as usize / 8;
            if frame == 0 { return Err("bad WAV format".into()); }
            let end = (body + size).min(b.len());
            let sample = |f: &[u8]| match (format, bits) {
                (3, 32) => Ok(f32::from_le_bytes(f[..4].try_into().unwrap()) as f64),
                (1, 16) => Ok(i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0),
                (1, 24) => Ok((i32::from_le_bytes([0, f[0], f[1], f[2]]) >> 8) as f64 / 8388608.0),
                (1, 32) => Ok(i32::from_le_bytes(f[..4].try_into().unwrap()) as f64 / 2147483648.0),
                _ => Err("unsupported WAV sample format".to_string()),
            };
            let bps = bits as usize / 8;
            let (mut l, mut r) = (Vec::new(), Vec::new());
            for f in b[body..end].chunks_exact(frame) {
                let a = sample(&f[..bps])?;
                l.push(a);
                r.push(if ch > 1 { sample(&f[bps..2 * bps])? } else { a });
            }
            return Ok((l, r, rate));
        }
        o = body + size + (size & 1);
    }
    Err("WAV file has no audio data".into())
}

/// FrostQore owner lock of an ML-DSA-87 public key: SHA3-256("QOIN_LOCK_V2" || 0x0104 || pk).
fn address(seed: &[u8; 32]) -> [u8; 32] {
    let (pk, _) = ml_dsa_87::KG::keygen_from_seed(seed);
    sha3(&[b"QOIN_LOCK_V2", &SUITE.to_be_bytes(), &pk.into_bytes()])
}

fn read_sound(path: &Path, kind: Kind) -> R<Vec<u8>> {
    let (x, rate) = read_wav(path)?;
    decode(kind, &x, rate)
}

#[allow(deprecated)]
fn phrase() -> R<Zeroizing<String>> {
    let p = if std::env::var_os("MQOIN_PHRASE_PIPE").is_some() {
        rpassword::read_password_from_bufread(&mut std::io::stdin().lock())
    } else {
        rpassword::prompt_password("25-word phrase: ")
    };
    normalize(&Zeroizing::new(p.map_err(|_| "phrase input")?))
}

fn unlock(path: &Path) -> R<Zeroizing<[u8; 32]>> {
    let body = read_sound(path, Kind::Key)?;
    unlock_seed(&body, &phrase()?)
}

fn run(args: &[String]) -> R<()> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["new", hz, out] => {
            let tone = SOLFEGGIO.iter().position(|f| f.to_string() == *hz)
                .ok_or("pick one of the solfeggio tones: 174 285 396 417 528 639 741 852 963")? as u8;
            let mut seed = Zeroizing::new([0u8; 32]);
            OsRng.fill_bytes(&mut *seed);
            let p = new_phrase();
            let body = lock_seed(&seed, &p, tone)?;
            let sound = render(Kind::Key, &body, RATE);
            let left: Vec<f64> = sound.0.iter().map(|v| (v * 32767.0).round().clamp(-32767.0, 32767.0) / 32768.0).collect();
            if *unlock_seed(&decode(Kind::Key, &left, RATE)?, &p)? != *seed { return Err("the key sound failed its own check".into()); }
            write_wav(Path::new(out), &sound)?;
            eprintln!("Wrote {out}. Your 25-word phrase (write it down, keep it private, it is shown once):\n\n  {}\n", p.as_str());
            println!("{}", hex::encode(address(&seed)));
        }
        ["address", key] => {
            let tone = read_sound(Path::new(key), Kind::Key)?[0] as usize;
            println!("{} made under {} Hz", hex::encode(address(&*unlock(Path::new(key))?)), SOLFEGGIO[tone]);
        }
        ["public", key, out] => {
            let tone = read_sound(Path::new(key), Kind::Key)?[0];
            let a = address(&*unlock(Path::new(key))?);
            let body: Vec<u8> = std::iter::once(tone).chain(a).collect();
            write_wav(Path::new(out), &render(Kind::Address, &body, RATE))?;
            println!("{}", hex::encode(a));
        }
        ["read-address", path] => {
            let body = read_sound(Path::new(path), Kind::Address)?;
            println!("{} made under {} Hz", hex::encode(&body[1..]), SOLFEGGIO[body[0] as usize]);
        }
        ["song", song, key, out] => {
            let body = read_sound(Path::new(key), Kind::Key)?;
            let (l, r, rate) = read_wav_stereo(Path::new(song))?;
            let (kl, kr) = render(Kind::Key, &body, rate);
            let gap = vec![0.0; rate as usize];
            let mix = |c: Vec<f64>, k: Vec<f64>| -> Vec<f64> { c.into_iter().chain(gap.iter().copied()).chain(k).collect() };
            write_wav_rate(Path::new(out), &(mix(l, kl), mix(r, kr)), rate)?;
            eprintln!("Wrote {out}: your song with the locked key at the end. It is safe to post only because the phrase stays private.");
        }
        ["vector", seed_hex] => {
            let seed: [u8; 32] = hex::decode(seed_hex).map_err(|_| "hex")?.try_into().map_err(|_| "32 bytes")?;
            println!("{}", hex::encode(address(&seed)));
        }
        _ => return Err(include_str!("main.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!")).collect::<Vec<_>>().join("\n")),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("{e}");
        exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phrase_lock_round_trip() {
        let seed = [0xA5u8; 32];
        let p = new_phrase();
        assert_eq!(p.split(' ').count(), 25);
        let body = lock_seed(&seed, &p, 6).unwrap();
        assert!(lock_seed(&seed, &p, 9).is_err());
        let (l, _) = render(Kind::Key, &body, RATE);
        let mut song = vec![0.0; 777_777];
        song.extend(&l);
        let back = decode(Kind::Key, &song, RATE).unwrap();
        assert_eq!(*unlock_seed(&back, &p).unwrap(), seed);
        assert!(unlock_seed(&back, &new_phrase()).is_err());
        assert!(decode(Kind::Address, &l, RATE).is_err());
    }
}
