//! FrozenOpus rehearsal network. Zero value, not reviewed, not a launch.
//!
//! * `ots`: one-time LM-OTS keys. A key signs once and is destroyed.
//! * `ledger`: balances held by one-time locks; spending rolls the rest to the next lock.
//! * `pool`, `proof`: optional private payments, hidden by STARK proofs.
//! * `seal`: the FroZen formats from FrosTether/frozen-ai (FZ1, FZPK1, FZKX1).
//! * `opus`: real Opus packets that carry sealed bytes in their padding.
//! * `link`: node-to-node links made of those packets, at a constant rate.
//! * `sound`: every payment and block as a tune that holds its hash.
//! * `tape`: the solfeggio tape of each mining round, and its two sides.
//! * `speed`: which Frozen AI model a device can run.
//! * `scrub`: swaps identifying details for stand-ins before a prompt leaves the device.
//! * `ai`: sealed AI jobs, relayed so that no single node sees both who and what.
pub mod ai;
pub mod coins;
pub mod ledger;
pub mod link;
pub mod node;
pub mod opus;
pub mod ots;
pub mod pool;
pub mod proof;
pub mod scrub;
pub mod seal;
pub mod sound;
pub mod speed;
pub mod tape;
pub mod wallet;

pub use qoin_primitives::{hash, Hash};
pub type R<T> = Result<T, String>;

pub fn random<const N: usize>() -> [u8; N] {
    use rand_core::RngCore;
    let mut b = [0; N];
    rand_core::OsRng.fill_bytes(&mut b);
    b
}
/// The public name of an ML-DSA-87 key. Miners and AI nodes always show theirs.
pub fn identity(key: &[u8]) -> Hash {
    hash(&[b"FROZEN-OPUS/IDENTITY/1", key])
}
/// Compare secrets without stopping at the first difference.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
pub fn unhex32(s: &str) -> R<Hash> {
    hex::decode(s)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| "expected 64 hex characters".into())
}
/// Write a private file so that a crash leaves either the old or the new version.
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> R<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let go = || -> std::io::Result<()> {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        #[cfg(unix)]
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    };
    go().map_err(|e| format!("could not save {}: {e}", path.display()))
}
