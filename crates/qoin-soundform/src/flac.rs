//! Lossless audio. Any FLAC encoder may be used: what counts is that the
//! decoded samples are the canonical ones, not how the file was packed.
use crate::{
    sound::{self, Exact, BITS, CHANNELS, FRAMES, RATE, SECONDS},
    Hash, R,
};
use flacenc::{
    bitsink::ByteSink,
    component::BitRepr,
    error::{SourceError, Verify},
    source::{Fill, Source},
};
use qoin_primitives::tape_b::TrackWave;

/// 3,125 whole blocks per track, and the largest size every player accepts.
const BLOCK: usize = 4608;

/// Renders the track as the encoder asks for it.
struct Track {
    wave: TrackWave,
    next: u32,
    ready: Vec<i32>,
}
impl Source for Track {
    fn channels(&self) -> usize {
        CHANNELS
    }
    fn bits_per_sample(&self) -> usize {
        BITS
    }
    fn sample_rate(&self) -> usize {
        RATE
    }
    fn read_samples<F: Fill>(&mut self, block: usize, dest: &mut F) -> Result<usize, SourceError> {
        while self.ready.len() < block * CHANNELS && self.next < SECONDS {
            self.ready.extend(
                sound::second(&self.wave, self.next)
                    .into_iter()
                    .map(i32::from),
            );
            self.next += 1;
        }
        let n = self.ready.len().min(block * CHANNELS);
        dest.fill_interleaved(&self.ready[..n])?;
        self.ready.drain(..n);
        Ok(n / CHANNELS)
    }
    fn len_hint(&self) -> Option<usize> {
        Some(FRAMES as usize)
    }
}

pub fn encode(seed: &Hash) -> R<Vec<u8>> {
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|_| "FLAC settings")?;
    let track = Track {
        wave: TrackWave::new(seed),
        next: 0,
        ready: vec![],
    };
    let stream =
        flacenc::encode_with_fixed_block_size(&config, track, BLOCK).map_err(|_| "FLAC encoder")?;
    let mut sink = ByteSink::new();
    stream.write(&mut sink).map_err(|_| "FLAC encoder")?;
    Ok(sink.into_inner())
}

/// Decode every sample and compare it with the canonical one.
pub fn verify(data: &[u8], seed: &Hash) -> R<()> {
    let mut reader = claxon::FlacReader::new(data).map_err(|_| "not a readable FLAC file")?;
    let info = reader.streaminfo();
    if (
        info.sample_rate as usize,
        info.channels as usize,
        info.bits_per_sample as usize,
    ) != (RATE, CHANNELS, BITS)
    {
        return Err("expected 48 kHz, stereo, 16-bit FLAC");
    }
    if info.samples.is_some_and(|n| n != FRAMES) {
        return Err("FLAC is not exactly five minutes long");
    }
    let mut exact = Exact::new(seed);
    let mut frames = reader.blocks();
    let mut buffer = vec![];
    while let Some(block) = frames
        .read_next_or_eof(buffer)
        .map_err(|_| "damaged FLAC")?
    {
        // A frame can declare its own layout, whatever the file header says.
        if block.channels() as usize != CHANNELS {
            return Err("expected 48 kHz, stereo, 16-bit FLAC");
        }
        for (l, r) in block.stereo_samples() {
            exact.push(l)?;
            exact.push(r)?;
        }
        buffer = block.into_buffer();
    }
    exact.finish()
}
