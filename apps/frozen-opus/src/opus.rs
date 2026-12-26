//! Opus packets that carry data.
//!
//! Every packet is a valid RFC 6716 packet with 20 ms of real audio. The data
//! sits in the packet's padding as an experimental extension (ID 120, see
//! draft-ietf-mlcodec-opus-extension), so any Opus decoder plays the audio and
//! skips the rest. The bytes are carried next to the sound, not inside it:
//! re-encoding the audio throws them away.
use crate::{sound, Hash, R};
use opusic_sys as sys;

pub const RATE: usize = 48_000;
pub const FRAME: usize = RATE / 50;
/// Size of every Opus packet on a link. With RTP, UDP and IPv6 headers it stays below 1280.
pub const PACKET: usize = 1188;
const AUDIO: usize = 60; // 24 kbit/s for 20 ms
const EXT: [u8; 3] = [120 << 1, b'F', 1]; // ID 120 to the end of the padding; experiment 'F', version 1
/// Data bytes available in each packet built from a 24 kbit/s frame.
pub const ROOM: usize = PACKET - 1 - AUDIO - 5 - EXT.len();

pub struct Encoder(*mut sys::OpusEncoder);
// SAFETY: libopus encoders have no thread affinity and this wrapper has exclusive access.
unsafe impl Send for Encoder {}
impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: the pointer came from opus_encoder_create and is freed once.
        unsafe { sys::opus_encoder_destroy(self.0) }
    }
}
impl Encoder {
    pub fn new() -> R<Self> {
        let mut err = 0;
        // Low-delay mode never uses the speech layer, which can leave a frame short and pad it itself.
        // SAFETY: plain values and a valid error pointer; the request/value pairs are documented ints.
        unsafe {
            let e = sys::opus_encoder_create(
                RATE as i32,
                1,
                sys::OPUS_APPLICATION_RESTRICTED_LOWDELAY,
                &mut err,
            );
            if e.is_null() || err != 0 {
                return Err("Opus encoder unavailable".into());
            }
            let e = Self(e);
            if sys::opus_encoder_ctl(e.0, sys::OPUS_SET_BITRATE_REQUEST, 24_000i32) != 0
                || sys::opus_encoder_ctl(e.0, sys::OPUS_SET_VBR_REQUEST, 0i32) != 0
            {
                return Err("Opus encoder settings".into());
            }
            Ok(e)
        }
    }
    /// One constant-size 20 ms mono frame.
    pub fn encode(&mut self, pcm: &[i16; FRAME]) -> R<Vec<u8>> {
        let mut out = vec![0; 1276];
        // SAFETY: the buffers match the lengths passed with them.
        let n = unsafe {
            sys::opus_encode(
                self.0,
                pcm.as_ptr(),
                FRAME as i32,
                out.as_mut_ptr(),
                out.len() as i32,
            )
        };
        // Code 0 (one frame) is what a 20 ms encoder call produces.
        if n != AUDIO as i32 || out[0] & 3 != 0 {
            return Err(format!(
                "unexpected Opus frame: {n} bytes, code {}, TOC {:#x}",
                out[0] & 3,
                out[0]
            ));
        }
        out.truncate(AUDIO);
        Ok(out)
    }
}

/// Put `data` (at most `ROOM` bytes) into the padding of an encoded frame.
/// The result is always exactly `PACKET` bytes long.
pub fn embed(frame: &[u8], data: &[u8]) -> R<Vec<u8>> {
    let (toc, audio) = frame.split_first().ok_or("empty frame")?;
    // Code 3 packet: TOC, frame count byte, padding length, frame, padding.
    let left = PACKET
        .checked_sub(2 + audio.len())
        .ok_or("frame too long")?;
    let n = (1..=6)
        .find(|n| left > *n && (left - n) / 254 + 1 == *n)
        .ok_or("no valid padding length")?;
    let pad = left - n;
    if data.len() + EXT.len() != pad {
        return Err(format!("expected {} data bytes", pad - EXT.len()));
    }
    let mut p = Vec::with_capacity(PACKET);
    p.extend([toc | 3, 0x41]); // one frame, padding present, constant bit rate
    p.extend(std::iter::repeat_n(255, n - 1));
    p.push((pad % 254) as u8);
    p.extend_from_slice(audio);
    p.extend(EXT);
    p.extend_from_slice(data);
    Ok(p)
}
/// Where the data starts in a packet made by `embed`.
pub fn extract(p: &[u8]) -> Option<usize> {
    if p.len() != PACKET || p[0] & 3 != 3 || p[1] != 0x41 {
        return None;
    }
    let (mut at, mut pad) = (2, 0);
    loop {
        let b = *p.get(at)?;
        at += 1;
        pad += if b == 255 { 254 } else { b as usize };
        if b != 255 {
            break;
        }
    }
    let start = PACKET.checked_sub(pad).filter(|s| *s >= at)?;
    (p.get(start..start + EXT.len())? == EXT).then_some(start + EXT.len())
}

/// The sound every link carries: the newest block's own tune, on repeat.
pub struct Hum {
    encoder: Encoder,
    tune: Vec<i16>,
    at: usize,
}
impl Hum {
    pub fn new() -> R<Self> {
        Ok(Self {
            encoder: Encoder::new()?,
            tune: sound::play(&crate::ledger::network()),
            at: 0,
        })
    }
    pub fn tune(&mut self, tip: &Hash) {
        self.tune = sound::play(tip);
        self.at = 0;
    }
    pub fn frame(&mut self) -> R<Vec<u8>> {
        let pcm = self.tune[self.at..self.at + FRAME].try_into().unwrap();
        self.at = (self.at + FRAME) % sound::LEN;
        self.encoder.encode(pcm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Decoder(*mut sys::OpusDecoder);
    impl Decoder {
        fn new() -> Self {
            let mut e = 0;
            // SAFETY: valid error pointer.
            Self(unsafe { sys::opus_decoder_create(RATE as i32, 1, &mut e) })
        }
        fn decode(&mut self, p: &[u8]) -> Vec<i16> {
            let mut pcm = vec![0; FRAME];
            // SAFETY: the buffers match the lengths passed with them.
            let n = unsafe {
                sys::opus_decode(
                    self.0,
                    p.as_ptr(),
                    p.len() as i32,
                    pcm.as_mut_ptr(),
                    FRAME as i32,
                    0,
                )
            };
            assert_eq!(n, FRAME as i32);
            pcm
        }
    }
    impl Drop for Decoder {
        fn drop(&mut self) {
            // SAFETY: created by opus_decoder_create, freed once.
            unsafe { sys::opus_decoder_destroy(self.0) }
        }
    }
    #[test]
    fn a_normal_decoder_hears_the_same_audio() {
        let mut hum = Hum::new().unwrap();
        let (mut plain, mut loaded) = (Decoder::new(), Decoder::new());
        let mut loud = 0;
        for i in 0..100u8 {
            let frame = hum.frame().unwrap();
            let data = vec![i.wrapping_mul(37); ROOM];
            let p = embed(&frame, &data).unwrap();
            assert_eq!(p.len(), PACKET);
            assert_eq!(p[extract(&p).unwrap()..], data);
            let a = plain.decode(&frame);
            assert_eq!(a, loaded.decode(&p));
            loud = loud.max(a.iter().map(|v| v.unsigned_abs()).max().unwrap());
        }
        assert!(loud > 4000, "the hum should be audible, got {loud}");
    }
    #[test]
    fn the_newest_block_can_be_heard_in_the_packets() {
        let mut hum = Hum::new().unwrap();
        let tip = crate::hash(&[b"a block"]);
        hum.tune(&tip);
        let mut d = Decoder::new();
        let mut pcm = vec![];
        for _ in 0..=sound::LEN / FRAME {
            pcm.extend(d.decode(&embed(&hum.frame().unwrap(), &[7; ROOM]).unwrap()));
        }
        const DELAY: usize = 120; // the codec's own look-ahead
        assert_eq!(sound::listen(&pcm[DELAY..]).unwrap(), tip);
    }
    #[test]
    fn malformed_packets_are_refused() {
        let frame = Hum::new().unwrap().frame().unwrap();
        assert!(embed(&frame, &[0; 10]).is_err());
        let p = embed(&frame, &[9; ROOM]).unwrap();
        for i in 0..70 {
            for v in [0, 1, 254, 255] {
                let mut b = p.clone();
                b[i] = v;
                let _ = extract(&b); // must not panic
            }
        }
        assert!(extract(&[255; PACKET]).is_none());
        assert!(extract(&p[..100]).is_none());
        assert!(extract(&frame).is_none());
    }
}
