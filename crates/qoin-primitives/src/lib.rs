pub mod asert;
pub mod genesis;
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

pub fn mainnet_id() -> Hash {
    hash(&[b"QOIN/mainnet/WAVEnote-v2/1337013370/3300000008241991/596364/758379/1000000/73/300/172800/0101"])
}

pub mod om;
