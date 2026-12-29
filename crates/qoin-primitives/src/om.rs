//! OM.WAV is pre-chain data. It has no transaction, owner or block subsidy.
use crate::{hash, mainnet_id, tape_b, Hash};
use sha3::{Digest, Sha3_256};
use std::io::{self, Read, Write};

pub const WAV_DIGEST: Hash = [0xa0,0x58,0xa5,0x80,0x4a,0xa2,0x8e,0xca,0xcf,0x61,0xdd,0xd1,0xaf,0xbb,0xc6,0x6a,0xaa,0xca,0x17,0x21,0xde,0x2d,0xd8,0x17,0xeb,0x14,0xc5,0x42,0x5d,0xc1,0xc6,0xa1];

pub fn network() -> Hash {
    hash(&[b"QOIN/OM/anchor/v2/shared-20-80-12", &mainnet_id(), &WAV_DIGEST])
}
/// Private OM rehearsal network. It runs the fair-launch rules (work-weighted
/// verifiers, 65/20/10/5 split, 13.37013370 start) ahead of the OM anchor, with a distinct network id and header magic, so no rehearsal
/// block, share, coin or signature is valid on the OM anchor or QOIN mainnet.
/// NEW (Dec 19 2026): not a recovered historical design; awaiting owner review.
pub fn rehearsal_network() -> Hash {
    hash(&[
        b"QOIN/OM-REHEARSAL/v4-split-65-20-10-5/zero-value/sine-window-288",
        &network(),
    ])
}
// QLC4 uses the QLC3 layout with a waveform seed and FrostSync v4 synthesis.
// The index is metadata. The caller must bind it and the seed to a verified block.
pub fn recipe(index: u64, seed: Hash) -> [u8; 49] {
    let mut raw = [0u8; 49];
    raw[..4].copy_from_slice(b"QLC4");
    raw[4..12].copy_from_slice(&index.to_le_bytes());
    raw[12..44].copy_from_slice(&seed);
    // 0..=8 is a solfeggio; 9 is the 432 Hz a genesis charter may name.
    let hz = tape_b::carrier_hz(&seed);
    raw[44] = tape_b::SOLFEGGIO_HZ.iter().position(|&t| t == hz).unwrap_or(9) as u8;
    let mut crc = u32::MAX;
    for &byte in &raw[..45] {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    raw[45..].copy_from_slice(&(!crc).to_le_bytes());
    raw
}
pub fn anchor_recipe() -> [u8; 49] {
    recipe(0, hash(&[b"QOIN/OM.WAV/v1/17"]))
}
pub fn render(out: impl Write) -> io::Result<()> {
    let seed: Hash = anchor_recipe()[12..44].try_into().unwrap();
    tape_b::write_wav(out, &seed, tape_b::DURATION_SECS)
}
pub fn verify(input: impl Read) -> io::Result<bool> {
    let mut digest = Sha3_256::new();
    let size = io::copy(&mut input.take(57_600_045), &mut digest)?;
    let got: Hash = digest.finalize().into();
    Ok(size == 57_600_044 && got == WAV_DIGEST)
}
#[test]
fn canonical_audio() {
    let raw = anchor_recipe();
    assert_eq!(raw[44], 6);
    assert_eq!(&raw[45..], &[0x60,0xfa,0x29,0x2c]);
    let mut digest = Sha3_256::new();
    render(&mut digest).unwrap();
    let got: Hash = digest.finalize().into();
    assert_eq!(got, WAV_DIGEST);
    assert!(!verify(&b"RIFF"[..]).unwrap());
}
