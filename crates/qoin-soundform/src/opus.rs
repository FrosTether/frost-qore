//! Listening copy: Ogg Opus, playable anywhere. Opus changes the samples, so
//! it can never stand in for them. `similarity` only catches a recording of
//! something else.
use crate::{
    sound::{self, CHANNELS, FRAMES, RATE, SECONDS},
    Hash, R,
};
use ogg::{PacketReader, PacketWriteEndInfo, PacketWriter};
use opusic_sys as sys;
use qoin_primitives::tape_b::TrackWave;
use std::io::Cursor;

pub const BITRATE: i32 = 48_000;
/// 20 ms.
const FRAME: usize = RATE / 50;
/// Longest frame an Opus packet can hold: 120 ms.
const FRAME_MAX: usize = RATE * 120 / 1000;
const PACKET_MAX: usize = 4000;
/// Every second of an honest copy correlates with the original above this.
pub const SIMILAR: f64 = 0.95;

struct Encoder(*mut sys::OpusEncoder);
impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: made by opus_encoder_create, freed once.
        unsafe { sys::opus_encoder_destroy(self.0) }
    }
}
impl Encoder {
    fn new() -> R<Self> {
        let mut err = 0;
        // SAFETY: plain values and a valid error pointer; the bitrate request takes an int.
        unsafe {
            let e = sys::opus_encoder_create(
                RATE as i32,
                CHANNELS as i32,
                sys::OPUS_APPLICATION_AUDIO,
                &mut err,
            );
            if e.is_null() || err != 0 {
                return Err("Opus encoder unavailable");
            }
            let e = Self(e);
            if sys::opus_encoder_ctl(e.0, sys::OPUS_SET_BITRATE_REQUEST, BITRATE) != 0 {
                return Err("Opus encoder settings");
            }
            Ok(e)
        }
    }
    /// Samples a decoder must skip at the start.
    fn lookahead(&self) -> R<u16> {
        let mut n = 0i32;
        // SAFETY: this request writes one int through the pointer.
        let ok = unsafe {
            sys::opus_encoder_ctl(self.0, sys::OPUS_GET_LOOKAHEAD_REQUEST, &mut n as *mut i32)
        };
        if ok != 0 {
            return Err("Opus encoder settings");
        }
        u16::try_from(n).map_err(|_| "Opus encoder settings")
    }
    fn encode(&mut self, pcm: &[i16]) -> R<Vec<u8>> {
        assert_eq!(pcm.len(), FRAME * CHANNELS);
        let mut out = vec![0; PACKET_MAX];
        // SAFETY: the buffers match the lengths passed with them.
        let n = unsafe {
            sys::opus_encode(
                self.0,
                pcm.as_ptr(),
                FRAME as i32,
                out.as_mut_ptr(),
                PACKET_MAX as i32,
            )
        };
        out.truncate(usize::try_from(n).map_err(|_| "Opus encoder")?);
        Ok(out)
    }
}

struct Decoder(*mut sys::OpusDecoder);
impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: made by opus_decoder_create, freed once.
        unsafe { sys::opus_decoder_destroy(self.0) }
    }
}
impl Decoder {
    fn new() -> R<Self> {
        let mut err = 0;
        // SAFETY: plain values and a valid error pointer.
        let d = unsafe { sys::opus_decoder_create(RATE as i32, CHANNELS as i32, &mut err) };
        if d.is_null() || err != 0 {
            return Err("Opus decoder unavailable");
        }
        Ok(Self(d))
    }
    fn decode<'a>(&mut self, packet: &[u8], out: &'a mut [i16]) -> R<&'a [i16]> {
        assert_eq!(out.len(), FRAME_MAX * CHANNELS);
        if packet.is_empty() {
            return Err("damaged Opus"); // libopus would invent sound for a lost packet
        }
        let len = i32::try_from(packet.len()).map_err(|_| "damaged Opus")?;
        // SAFETY: the buffers match the lengths passed with them.
        let n = unsafe {
            sys::opus_decode(
                self.0,
                packet.as_ptr(),
                len,
                out.as_mut_ptr(),
                FRAME_MAX as i32,
                0,
            )
        };
        let n = usize::try_from(n).map_err(|_| "damaged Opus")?;
        Ok(&out[..n * CHANNELS])
    }
}

fn head(skip: u16) -> Vec<u8> {
    let mut h = b"OpusHead\x01\x02".to_vec();
    h.extend(skip.to_le_bytes());
    h.extend((RATE as u32).to_le_bytes());
    h.extend([0; 3]); // no gain, plain stereo
    h
}

pub fn encode(seed: &Hash) -> R<Vec<u8>> {
    let mut encoder = Encoder::new()?;
    let skip = encoder.lookahead()?;
    let serial = u32::from_le_bytes(seed[..4].try_into().expect("four bytes"));
    let mut ogg = PacketWriter::new(Cursor::new(vec![]));
    let mut put = |data: Vec<u8>, end, at| {
        ogg.write_packet(data, serial, end, at)
            .map_err(|_| "Ogg writer")
    };
    put(head(skip), PacketWriteEndInfo::EndPage, 0)?;
    let vendor = b"frost-qore";
    let tags = [
        &b"OpusTags"[..],
        &(vendor.len() as u32).to_le_bytes(),
        vendor,
        &[0; 4],
    ]
    .concat();
    put(tags, PacketWriteEndInfo::EndPage, 0)?;

    let track = TrackWave::new(seed);
    // The codec runs `skip` samples late, so extra silence pushes the end out.
    let total = FRAMES + u64::from(skip);
    let packets = total.div_ceil(FRAME as u64);
    let mut n = 0;
    for s in 0..=SECONDS {
        let pcm = if s < SECONDS {
            sound::second(&track, s)
        } else {
            vec![0; RATE * CHANNELS]
        };
        for frame in pcm.chunks_exact(FRAME * CHANNELS) {
            if n == packets {
                break;
            }
            n += 1;
            let end = match n {
                _ if n == packets => PacketWriteEndInfo::EndStream,
                _ if n % 50 == 0 => PacketWriteEndInfo::EndPage,
                _ => PacketWriteEndInfo::NormalPacket,
            };
            put(encoder.encode(frame)?, end, (n * FRAME as u64).min(total))?;
        }
    }
    Ok(ogg.into_inner().into_inner())
}

/// Sums for the correlation of one second of one channel.
#[derive(Clone, Copy, Default)]
struct Match {
    both: f64,
    ours: f64,
    theirs: f64,
}
impl Match {
    fn add(&mut self, a: i16, b: i16) {
        let (a, b) = (f64::from(a), f64::from(b));
        self.both += a * b;
        self.ours += a * a;
        self.theirs += b * b;
    }
    fn value(self) -> f64 {
        if self.ours == 0.0 || self.theirs == 0.0 {
            return 0.0;
        }
        self.both / (self.ours * self.theirs).sqrt()
    }
}

/// Decode the whole file and return its worst one-second correlation with the
/// canonical samples: 1 is identical, near 0 is unrelated. Refuses a file that
/// isn't exactly five minutes of 48 kHz stereo.
pub fn similarity(data: &[u8], seed: &Hash) -> R<f64> {
    let mut ogg = PacketReader::new(Cursor::new(data));
    let mut packet = || ogg.read_packet().map_err(|_| "damaged Ogg");
    let first = packet()?.ok_or("not an Opus file")?;
    let serial = first.stream_serial();
    let h = &first.data;
    if h.len() != 19 || h[..8] != *b"OpusHead" || h[8] >> 4 != 0 {
        return Err("not an Opus file");
    }
    if h[9] as usize != CHANNELS || h[16..19] != [0; 3] {
        return Err("expected plain stereo Opus");
    }
    let mut skip = u16::from_le_bytes([h[10], h[11]]) as usize;
    let total = FRAMES + skip as u64;
    if !packet()?.is_some_and(|p| p.data.starts_with(b"OpusTags") && p.stream_serial() == serial) {
        return Err("not an Opus file");
    }
    let track = TrackWave::new(seed);
    let mut decoder = Decoder::new()?;
    let mut out = vec![0; FRAME_MAX * CHANNELS];
    let (mut ours, mut at, mut done) = (sound::second(&track, 0), 0, 0);
    let mut sums = [Match::default(); CHANNELS];
    let (mut worst, mut ended) = (1f64, false);
    while let Some(p) = packet()? {
        if ended || p.stream_serial() != serial {
            return Err("extra streams in the Opus file");
        }
        ended = p.last_in_stream();
        if ended && p.absgp_page() != total {
            return Err("Opus is not exactly five minutes long");
        }
        for pair in decoder.decode(&p.data, &mut out)?.chunks_exact(CHANNELS) {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if done == SECONDS {
                continue; // padding after the end
            }
            for c in 0..CHANNELS {
                sums[c].add(ours[at + c], pair[c]);
            }
            at += CHANNELS;
            if at == ours.len() {
                worst = sums.iter().fold(worst, |w, s| w.min(s.value()));
                sums = Default::default();
                (done, at) = (done + 1, 0);
                if done < SECONDS {
                    ours = sound::second(&track, done);
                }
            }
        }
    }
    if !ended || done != SECONDS {
        return Err("Opus is not exactly five minutes long");
    }
    Ok(worst)
}
