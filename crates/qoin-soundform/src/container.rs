//! Byte layout. Integers are little-endian. Every container has exactly one
//! encoding, and anything else is refused.
use crate::{sound, Hash, R};
use qoin_consensus::{Block, EMPTY, MAX_BLOCK_BYTES};
use qoin_crypto::{check, lock, public, sign, Secret, ML, ML65, SLH128, SLH192};
use qoin_primitives::{hash, header::DEV_MAGIC};

pub const MAGIC: [u8; 4] = *b"FCSF";
pub const VERSION: u16 = 1;
pub const HEADER_BYTES: usize = 280;
/// FrostSync v4 samples, cut 148 + 148 + 4 seconds.
pub const PROFILE_FROSTSYNC_V4: u16 = 1;
/// The payload is one serialized block.
pub const PAYLOAD_BLOCK: u16 = 1;
pub const MAX_SIGNATURES: usize = 4;
/// Raw samples are 57.6 MB, so no honest FLAC is larger than this.
pub const MAX_FLAC: usize = 60_000_000;
pub const MAX_OPUS: usize = 8_000_000;
const TRAILER: usize = 32;
const SIGNATURE_BYTES_MAX: usize = 2 + 48 + 16_224;
/// No valid container is larger.
pub const MAX_BYTES: usize = HEADER_BYTES
    + 3
    + MAX_BLOCK_BYTES
    + MAX_SIGNATURES * SIGNATURE_BYTES_MAX
    + 2 * 6
    + MAX_FLAC
    + MAX_OPUS
    + TRAILER;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u16)]
pub enum Codec {
    /// Lossless. The only codec a container may name as canonical.
    Flac = 1,
    /// Lossy. For listening and streaming, never evidence of the samples.
    Opus = 2,
}
impl Codec {
    fn parse(n: u16) -> R<Self> {
        match n {
            1 => Ok(Self::Flac),
            2 => Ok(Self::Opus),
            _ => Err("unknown codec"),
        }
    }
    fn limit(self) -> usize {
        match self {
            Self::Flac => MAX_FLAC,
            Self::Opus => MAX_OPUS,
        }
    }
}

/// The part that is hashed into the container ID. It commits to the payload
/// and the samples by digest, so both can be dropped later without changing
/// the ID or breaking a signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub profile: u16,
    pub payload_kind: u16,
    pub payload_len: u32,
    pub network: Hash,
    pub height: u64,
    pub previous: Hash,
    pub block: Hash,
    /// Wave seed: the 32 bytes the whole track is made from.
    pub seed: Hash,
    pub payload_hash: Hash,
    /// Tape A, Tape B, continuity.
    pub parts: [Hash; 3],
}
impl Header {
    pub fn bytes(&self) -> [u8; HEADER_BYTES] {
        [
            &MAGIC[..],
            &VERSION.to_le_bytes(),
            &(Codec::Flac as u16).to_le_bytes(),
            &self.profile.to_le_bytes(),
            &self.payload_kind.to_le_bytes(),
            &self.payload_len.to_le_bytes(),
            &self.network,
            &self.height.to_le_bytes(),
            &self.previous,
            &self.block,
            &self.seed,
            &self.payload_hash,
            &self.parts[0],
            &self.parts[1],
            &self.parts[2],
        ]
        .concat()
        .try_into()
        .expect("fixed fields")
    }
    fn parse(b: &mut Reader) -> R<Self> {
        if b.array()? != MAGIC {
            return Err("not a FrostChain container");
        }
        if b.u16()? != VERSION {
            return Err("unsupported container version");
        }
        if Codec::parse(b.u16()?)? != Codec::Flac {
            return Err("the canonical codec must be lossless");
        }
        let profile = b.u16()?;
        if profile != PROFILE_FROSTSYNC_V4 {
            return Err("unknown Soundform profile");
        }
        let payload_kind = b.u16()?;
        if payload_kind != PAYLOAD_BLOCK {
            return Err("unknown payload kind");
        }
        let payload_len = u32::from_le_bytes(b.array()?);
        if payload_len == 0 || payload_len as usize > MAX_BLOCK_BYTES {
            return Err("payload length");
        }
        Ok(Self {
            profile,
            payload_kind,
            payload_len,
            network: b.array()?,
            height: u64::from_le_bytes(b.array()?),
            previous: b.array()?,
            block: b.array()?,
            seed: b.array()?,
            payload_hash: b.array()?,
            parts: [b.array()?, b.array()?, b.array()?],
        })
    }
    /// The container ID.
    pub fn id(&self) -> Hash {
        hash(&[b"FROSTCHAIN/CONTAINER/ID/1", &self.bytes()])
    }
    pub fn fingerprint(&self) -> Hash {
        sound::fingerprint(self.profile, &self.parts)
    }
}

pub fn payload_hash(payload: &[u8]) -> Hash {
    hash(&[b"FROSTCHAIN/CONTAINER/PAYLOAD/1", payload])
}

/// Reads a block and refuses one that can't name its own network. QDEV chains
/// have a throwaway network ID that isn't in the block.
pub fn open_block(raw: &[u8]) -> R<Block> {
    let block = Block::parse(raw)?;
    if block.bytes() != raw {
        return Err("block is not in its canonical form");
    }
    if block.h.magic == DEV_MAGIC {
        return Err("development blocks don't name their network");
    }
    if block.wave_network() == EMPTY {
        return Err("load this chain's genesis charter first (QOIN_CHARTER)");
    }
    if block.salt == EMPTY {
        return Err("block is not sealed");
    }
    Ok(block)
}

/// Does the block header commit to this first half of the track?
pub fn sealed_with(block: &Block, half: Hash) -> bool {
    let mut again = block.clone();
    again.seal(block.salt, half);
    again.h.tx_merkle_root == block.h.tx_merkle_root
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Signature {
    pub suite: u16,
    pub public: Vec<u8>,
    pub signature: Vec<u8>,
}
impl Signature {
    /// Public key and signature lengths of a suite.
    fn sizes(suite: u16) -> R<(usize, usize)> {
        match suite {
            ML => Ok((2592, 4627)),
            ML65 => Ok((1952, 3309)),
            SLH128 => Ok((32, 7856)),
            SLH192 => Ok((48, 16_224)),
            _ => Err("unknown signature suite"),
        }
    }
    fn message(suite: u16, id: &Hash) -> Hash {
        hash(&[
            b"FROSTCHAIN/CONTAINER/SIGNATURE/1",
            &suite.to_le_bytes(),
            id,
        ])
    }
    /// The signer, named the way wallets name a key.
    pub fn signer(&self) -> R<Hash> {
        lock(self.suite, &self.public)
    }
    pub fn check(&self, id: &Hash) -> R<()> {
        check(
            self.suite,
            &self.public,
            &Self::message(self.suite, id),
            &self.signature,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub codec: Codec,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub header: Header,
    /// None once pruned.
    pub payload: Option<Vec<u8>>,
    signatures: Vec<Signature>,
    attachments: Vec<Attachment>,
}
impl Container {
    /// Wrap a sealed block. Rebuilds its Soundform and refuses a block whose
    /// header commits to different samples.
    pub fn from_block(raw: &[u8]) -> R<Self> {
        let block = open_block(raw)?;
        let seed = block.wave_seed();
        let digests = sound::digests(&seed);
        if !sealed_with(&block, digests.halves[0]) {
            return Err("block header doesn't commit to this Soundform");
        }
        if raw.len() > MAX_BLOCK_BYTES {
            return Err("block is too large");
        }
        Ok(Self {
            header: Header {
                profile: PROFILE_FROSTSYNC_V4,
                payload_kind: PAYLOAD_BLOCK,
                payload_len: raw.len() as u32,
                network: block.wave_network(),
                height: block.h.height,
                previous: block.h.prev_block_id,
                block: block.h.block_id(),
                seed,
                payload_hash: payload_hash(raw),
                parts: digests.parts,
            },
            payload: Some(raw.to_vec()),
            signatures: vec![],
            attachments: vec![],
        })
    }
    pub fn id(&self) -> Hash {
        self.header.id()
    }
    pub fn signatures(&self) -> &[Signature] {
        &self.signatures
    }
    pub fn attachments(&self) -> &[Attachment] {
        &self.attachments
    }
    pub fn attachment(&self, codec: Codec) -> Option<&[u8]> {
        self.attachments
            .iter()
            .find(|a| a.codec == codec)
            .map(|a| &a.data[..])
    }
    /// Sign the container ID. Use a key made for containers, not a wallet key.
    pub fn sign(&mut self, suite: u16, secret: &Secret) -> R<()> {
        Signature::sizes(suite)?;
        let key = public(suite, secret)?;
        self.signatures
            .retain(|s| s.suite != suite || s.public != key);
        if self.signatures.len() == MAX_SIGNATURES {
            return Err("too many signatures");
        }
        let signature = sign(suite, secret, &Signature::message(suite, &self.id()))?;
        self.signatures.push(Signature {
            suite,
            public: key,
            signature,
        });
        self.signatures.sort();
        Ok(())
    }
    /// Add or replace the audio for one codec.
    pub fn attach(&mut self, codec: Codec, data: Vec<u8>) -> R<()> {
        if data.is_empty() || data.len() > codec.limit() {
            return Err("attachment length");
        }
        self.attachments.retain(|a| a.codec != codec);
        self.attachments.push(Attachment { codec, data });
        self.attachments.sort_by_key(|a| a.codec);
        Ok(())
    }
    /// Drop the audio. It can be made again from the seed.
    pub fn strip_audio(&mut self) {
        self.attachments.clear();
    }
    /// Drop the block. The ID and signatures still hold, but the block has to
    /// come from somewhere else to be read again.
    pub fn prune_payload(&mut self) {
        self.payload = None;
    }

    pub fn bytes(&self) -> Vec<u8> {
        let audio: usize = self.attachments.iter().map(|a| a.data.len()).sum();
        let mut out = Vec::with_capacity(audio + 65_536);
        out.extend(self.header.bytes());
        out.push(self.payload.is_some().into());
        out.extend(self.payload.iter().flatten());
        out.push(self.signatures.len() as u8);
        for s in &self.signatures {
            out.extend(s.suite.to_le_bytes());
            out.extend(&s.public);
            out.extend(&s.signature);
        }
        out.push(self.attachments.len() as u8);
        for a in &self.attachments {
            out.extend((a.codec as u16).to_le_bytes());
            out.extend((a.data.len() as u32).to_le_bytes());
            out.extend(&a.data);
        }
        let sum = file_hash(&out);
        out.extend(sum);
        out
    }

    /// Structure only: no signature, block or audio is checked here. See
    /// `verify`.
    pub fn parse(raw: &[u8]) -> R<Self> {
        if raw.len() > MAX_BYTES {
            return Err("container is too large");
        }
        let body = raw
            .len()
            .checked_sub(TRAILER)
            .ok_or("container is cut short")?;
        let (body, sum) = raw.split_at(body);
        let mut b = Reader(body);
        let header = Header::parse(&mut b)?;
        if file_hash(body) != sum {
            return Err("container is damaged");
        }
        let payload = match b.u8()? {
            0 => None,
            1 => Some(b.take(header.payload_len as usize)?.to_vec()),
            _ => return Err("payload flag"),
        };
        if payload
            .as_ref()
            .is_some_and(|p| payload_hash(p) != header.payload_hash)
        {
            return Err("payload doesn't match the header");
        }
        let count = b.u8()? as usize;
        if count > MAX_SIGNATURES {
            return Err("too many signatures");
        }
        let mut signatures: Vec<Signature> = Vec::with_capacity(count);
        for _ in 0..count {
            let suite = b.u16()?;
            let (key, signature) = Signature::sizes(suite)?;
            let next = Signature {
                suite,
                public: b.take(key)?.to_vec(),
                signature: b.take(signature)?.to_vec(),
            };
            if signatures
                .last()
                .is_some_and(|last| (last.suite, &last.public) >= (next.suite, &next.public))
            {
                return Err("signatures are repeated or out of order");
            }
            signatures.push(next);
        }
        let count = b.u8()?;
        let mut attachments: Vec<Attachment> = vec![];
        for _ in 0..count {
            let codec = Codec::parse(b.u16()?)?;
            if attachments.last().is_some_and(|last| last.codec >= codec) {
                return Err("attachments are repeated or out of order");
            }
            let len = u32::from_le_bytes(b.array()?) as usize;
            if len == 0 || len > codec.limit() {
                return Err("attachment length");
            }
            attachments.push(Attachment {
                codec,
                data: b.take(len)?.to_vec(),
            });
        }
        if !b.0.is_empty() {
            return Err("extra bytes in the container");
        }
        Ok(Self {
            header,
            payload,
            signatures,
            attachments,
        })
    }
}

/// Catches accidental damage anywhere in the file. Anyone can recompute it, so
/// it says nothing about who made the file.
fn file_hash(body: &[u8]) -> Hash {
    hash(&[b"FROSTCHAIN/CONTAINER/FILE/1", body])
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n).ok_or("container is cut short")?;
        self.0 = rest;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> R<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("length taken"))
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }
}
