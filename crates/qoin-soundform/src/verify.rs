//! Every check a container supports without a chain.
use crate::{
    container::{open_block, sealed_with, Codec, Container},
    flac, opus, sound, Hash, R,
};

/// What was checked. None of it says the block is on a chain: compare `block`
/// with a node you trust.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub id: Hash,
    pub block: Hash,
    pub fingerprint: Hash,
    /// The block was present, and every header field was derived from it again.
    /// False for a pruned container, where only the signers vouch for them.
    pub block_checked: bool,
    /// Suite and lock of each valid signature. A signature only means
    /// something if you already trust that lock.
    pub signers: Vec<(u16, Hash)>,
    /// Every sample of the attached FLAC is canonical.
    pub flac: bool,
    /// Worst one-second match of the attached Opus copy. A hint, not proof.
    pub opus: Option<f64>,
}

pub fn verify(c: &Container) -> R<Report> {
    let h = &c.header;
    let id = c.id();
    let signers = c
        .signatures()
        .iter()
        .map(|s| {
            s.check(&id)?;
            Ok((s.suite, s.signer()?))
        })
        .collect::<R<_>>()?;
    let digests = sound::digests(&h.seed);
    if digests.parts != h.parts {
        return Err("Soundform fingerprint doesn't match its seed");
    }
    if let Some(raw) = &c.payload {
        let block = open_block(raw)?;
        if block.wave_network() != h.network {
            return Err("block belongs to another network");
        }
        if (block.h.height, block.h.prev_block_id, block.h.block_id())
            != (h.height, h.previous, h.block)
        {
            return Err("header doesn't describe this block");
        }
        if block.wave_seed() != h.seed || !sealed_with(&block, digests.halves[0]) {
            return Err("Soundform belongs to another block");
        }
    }
    let flac = match c.attachment(Codec::Flac) {
        Some(data) => {
            flac::verify(data, &h.seed)?;
            true
        }
        None => false,
    };
    let opus = c
        .attachment(Codec::Opus)
        .map(|data| opus::similarity(data, &h.seed))
        .transpose()?;
    if opus.is_some_and(|s| s < opus::SIMILAR) {
        return Err("Opus copy is not this Soundform");
    }
    Ok(Report {
        id,
        block: h.block,
        fingerprint: h.fingerprint(),
        block_checked: c.payload.is_some(),
        signers,
        flac,
        opus,
    })
}
