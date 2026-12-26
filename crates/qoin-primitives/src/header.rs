use sha3::{Digest, Sha3_256};

pub const MAINNET_MAGIC: [u8; 4] = *b"QOIN";
pub const TESTNET_MAGIC: [u8; 4] = *b"QTST";
pub const PROTOCOL_VERSION: u16 = 2;
pub const HEADER_SIZE: usize = 104;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapeAHeader {
    pub magic: [u8; 4],
    pub protocol_version: u16,
    pub active_suite_flags: u16,
    pub height: u64,
    pub timestamp: u64,
    pub prev_block_id: [u8; 32],
    pub tx_merkle_root: [u8; 32],
    pub compact_target_u64: u64,
    pub nonce: u64,
}

impl TapeAHeader {
    pub fn to_bytes(&self) -> [u8; HEADER_SIZE] {
        let mut buf = [0u8; HEADER_SIZE];
        buf[0..4].copy_from_slice(&self.magic);
        buf[4..6].copy_from_slice(&self.protocol_version.to_le_bytes());
        buf[6..8].copy_from_slice(&self.active_suite_flags.to_le_bytes());
        buf[8..16].copy_from_slice(&self.height.to_le_bytes());
        buf[16..24].copy_from_slice(&self.timestamp.to_le_bytes());
        buf[24..56].copy_from_slice(&self.prev_block_id);
        buf[56..88].copy_from_slice(&self.tx_merkle_root);
        buf[88..96].copy_from_slice(&self.compact_target_u64.to_le_bytes());
        buf[96..104].copy_from_slice(&self.nonce.to_le_bytes());
        buf
    }

    pub fn block_id(&self) -> [u8; 32] {
        let mut hasher = Sha3_256::new();
        hasher.update(b"WAVENOTE_TAPE_A_HDR_V2");
        hasher.update(self.to_bytes());
        hasher.finalize().into()
    }
}
// Genesis test inputs: magic="QOIN", protocol_version=2, active_suite_flags=0x0101,
// height=0, timestamp=1_798_761_600, prev_block_id=[0u8;32],
// tx_merkle_root=SHA3-256(b"QOIN-GENESIS-COINBASE-V2"), compact_target_u64=1, nonce=0

pub const OM_MAGIC: [u8; 4] = *b"QOM1";
pub const DEV_MAGIC: [u8; 4] = *b"QDEV";
/// Private zero-value rehearsal of the OM shared-reward rules. Never mainnet.
pub const REHEARSAL_MAGIC: [u8; 4] = *b"QOMR";
/// Private zero-value chain started from a genesis charter. Never mainnet.
pub const GENESIS_MAGIC: [u8; 4] = *b"QGEN";

impl TapeAHeader {
    pub fn parse(b: &[u8], expected: [u8; 4]) -> Option<Self> {
        if b.len() != HEADER_SIZE
            || ![MAINNET_MAGIC, TESTNET_MAGIC, DEV_MAGIC, OM_MAGIC, REHEARSAL_MAGIC, GENESIS_MAGIC].contains(&expected)
            || b[..4] != expected
            || b[4..6] != PROTOCOL_VERSION.to_le_bytes()
        {
            return None;
        }
        let active_suite_flags = u16::from_le_bytes(b[6..8].try_into().ok()?);
        let compact_target_u64 = u64::from_le_bytes(b[88..96].try_into().ok()?);
        if !matches!(active_suite_flags, 0x101..=0x104) || compact_target_u64 == 0 {
            return None;
        }
        Some(Self {
            magic: expected,
            protocol_version: PROTOCOL_VERSION,
            active_suite_flags,
            height: u64::from_le_bytes(b[8..16].try_into().ok()?),
            timestamp: u64::from_le_bytes(b[16..24].try_into().ok()?),
            prev_block_id: b[24..56].try_into().ok()?,
            tx_merkle_root: b[56..88].try_into().ok()?,
            compact_target_u64,
            nonce: u64::from_le_bytes(b[96..].try_into().ok()?),
        })
    }
}
pub fn reference_genesis() -> TapeAHeader {
    TapeAHeader {
        magic: MAINNET_MAGIC,
        protocol_version: 2,
        active_suite_flags: 0x101,
        height: 0,
        timestamp: 1_798_761_600,
        prev_block_id: [0; 32],
        tx_merkle_root: Sha3_256::digest(b"QOIN-GENESIS-COINBASE-V2").into(),
        compact_target_u64: 1,
        nonce: 0,
    }
}
