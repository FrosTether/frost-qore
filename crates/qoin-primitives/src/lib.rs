pub mod asert;
pub mod genesis;
pub mod imprint;
pub mod header;
pub mod monetary;
pub mod q_lut;
pub mod tape_b;
pub type Hash = [u8; 32];
pub fn hash(parts: &[&[u8]]) -> Hash {
    use sha3::{Digest, Sha3_256};
    let mut h = Sha3_256::new();
    for part in parts {
        h.update(part);
    }
    h.finalize().into()
}

/// QOIN mainnet. The id spells out every rule that changed together on
/// Jan 1 2027: the exact 33,000,000 cap, the 300 s minimum with a 330 s aim
/// and one-hour half-life, the higher starting difficulty (0x1e400000, about
/// 262,000 hashes a block), SLH-DSA-SHAKE-192s key recovery (recovery.rs
/// in qoin-consensus) and the ML-DSA-87 suite (0x0104). No genesis is
/// pinned for it yet, so a node refuses every block 0 until one is reviewed.
pub fn mainnet_id() -> Hash {
    hash(&[b"QOIN/mainnet/WAVEnote-v3/1337013370/3300000000000000/596364/758379/1000000/73/min300-aim330-half3600/start1e400000/recover-slh192/0104"])
}
/// The retired QOIN-RC candidate id (old cap, old pace, ML-DSA-65 suite). Its
/// disposable genesis no longer opens. The OM anchor and OM-REHEARSAL ids are
/// still derived from it, so those zero-value chains keep their ids.
pub fn rc_id() -> Hash {
    hash(&[b"QOIN/mainnet/WAVEnote-v2/1337013370/3300000008241991/596364/758379/1000000/73/300/172800/0101"])
}

pub mod om;
