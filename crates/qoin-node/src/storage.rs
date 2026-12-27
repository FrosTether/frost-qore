//! The rehearsal block store is append-only. A block file is authoritative
//! only after its bytes have been verified again by Chain/State. Temporary
//! staging names are not records; local QTST receipts are admission data, not
//! consensus, and are not needed by the read-only audit.
use qoin_consensus::{Block, MAX_BLOCK_BYTES};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::R;

static STAGE_ID: AtomicU64 = AtomicU64::new(0);

/// Read at most max+1 bytes from a regular file, using the same opened handle
/// for metadata and reads. On Unix refuse symlinks and avoid blocking on a FIFO
/// if a path changes between directory enumeration and open.
pub(super) fn read_bounded(path: &Path, max: usize) -> R<Vec<u8>> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err("not a regular store file".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err("not a regular store file".into());
    }
    if meta.len() > max as u64 {
        return Err("oversize store file".into());
    }
    let mut raw = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut raw)?;
    if raw.len() > max {
        return Err("oversize store file".into());
    }
    Ok(raw)
}

/// Stage in the target's directory, sync bytes, and install by a no-clobber
/// hard link. Never replace a committed file. False means another writer or
/// an earlier interrupted call already installed the name; the caller must
/// validate the existing bytes. Sync the directory before reporting success.
/// Old process staging files are ignored on replay; PID reuse is harmless.
pub(super) fn publish_once(path: &Path, raw: &[u8]) -> R<bool> {
    let dir = path.parent().ok_or("missing store directory")?;
    let mut stage: Option<(PathBuf, File)> = None;
    for _ in 0..1024 {
        let name = dir.join(format!(
            ".qoin-stage-{}-{}.tmp",
            std::process::id(),
            STAGE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        match File::create_new(&name) {
            Ok(file) => {
                stage = Some((name, file));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    let (tmp, mut file) = stage.ok_or("too many occupied staging names")?;
    let staged = file.write_all(raw).and_then(|_| file.sync_all());
    drop(file);
    let result = (|| -> R<bool> {
        staged?;
        let installed = match fs::hard_link(&tmp, path) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e.into()),
        };
        // Also sync on idempotent recovery of a name installed before a
        // failed/aborted directory sync. Never advance in-memory state before
        // this returns.
        File::open(dir)?.sync_all()?;
        Ok(installed)
    })();
    // The record is already durable if result is Ok. A stale temporary name
    // is harmless and never parsed as a block. Do not delete anything except
    // this call's newly created temporary file.
    let _ = fs::remove_file(&tmp);
    result
}

fn block_name(block: &Block) -> String {
    format!(
        "{:06}-{}.blk",
        block.h.height,
        hex::encode(block.h.block_id())
    )
}

/// Publish block bytes only after Chain validation. An exact existing file is
/// an idempotent retry; a conflicting record is an error, not an overwrite.
pub(super) fn store_block(dir: &Path, block: &Block) -> R<()> {
    let raw = block.bytes();
    if raw.len() > MAX_BLOCK_BYTES {
        return Err("oversize block".into());
    }
    let path = dir.join(block_name(block));
    if !publish_once(&path, &raw)? && read_bounded(&path, MAX_BLOCK_BYTES)? != raw {
        return Err("conflicting committed block file".into());
    }
    Ok(())
}

/// Bounded deterministic replay candidates. Only committed .blk names count;
/// malformed/truncated/oversize/symlinked records fail closed. Parse all files
/// before returning. Validation and fork choice still run in Chain::ingest_at.
pub(super) fn read_blocks(dir: &Path, max_records: usize) -> R<Vec<Block>> {
    let mut blocks = Vec::new();
    for f in fs::read_dir(dir)? {
        let path = f?.path();
        if !path.extension().is_some_and(|e| e == "blk") {
            continue;
        }
        if blocks.len() >= max_records {
            return Err("bounded development run full".into());
        }
        let raw = read_bounded(&path, MAX_BLOCK_BYTES)?;
        let block = Block::parse(&raw)?;
        if path.file_name().and_then(|n| n.to_str()) != Some(block_name(&block).as_str()) {
            return Err("block filename mismatch".into());
        }
        if block.bytes() != raw {
            return Err("noncanonical block bytes".into());
        }
        blocks.push(block);
    }
    blocks.sort_unstable_by_key(|b| (b.h.height, b.h.block_id()));
    Ok(blocks)
}

/// Local receipt files are bounded decimal timestamps, not ledger records.
pub(super) fn receipt_time(path: &Path) -> R<u64> {
    let raw = read_bounded(path, 20)?;
    if raw.is_empty() || !raw.iter().all(u8::is_ascii_digit) {
        return Err("invalid reward clock receipt".into());
    }
    Ok(std::str::from_utf8(&raw)?.parse()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> R<Self> {
            let dir = std::env::temp_dir().join(format!(
                "qoin-storage-test-{}-{}-{}",
                std::process::id(),
                SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
                STAGE_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir)?;
            Ok(Self(dir))
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            // Test-owned disposable directory only.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> R<Block> {
        Ok(Block::parse(&hex::decode(
            include_str!("../../../scripts/rc-genesis.hex").trim(),
        )?)?)
    }

    #[test]
    fn append_is_idempotent_and_never_overwrites_conflicting_bytes() -> R<()> {
        let d = Scratch::new()?;
        let b = fixture()?;
        let p = d.0.join(block_name(&b));
        // Pretend an earlier process crashed with a staging file. It should
        // survive intact and not appear in the replay set.
        let stale = d.0.join(format!(
            ".qoin-stage-{}-{}.tmp",
            std::process::id(),
            STAGE_ID.load(Ordering::Relaxed)
        ));
        fs::write(&stale, b"partial old staging")?;
        store_block(&d.0, &b)?;
        store_block(&d.0, &b)?;
        assert_eq!(read_bounded(&p, MAX_BLOCK_BYTES)?, b.bytes());
        let mut wrong = b.clone();
        wrong.payout += 1; // header ID still matches, full bytes do not
        assert_eq!(wrong.h.block_id(), b.h.block_id());
        assert!(store_block(&d.0, &wrong)
            .unwrap_err()
            .to_string()
            .contains("conflicting committed block"));
        assert_eq!(fs::read(&p)?, b.bytes());
        assert_eq!(fs::read(stale)?, b"partial old staging");
        assert_eq!(read_blocks(&d.0, 512)?.len(), 1);
        Ok(())
    }

    #[test]
    fn read_rejects_truncation_oversize_and_wrong_filename() -> R<()> {
        let d = Scratch::new()?;
        let b = fixture()?;
        let path = d.0.join(block_name(&b));
        let raw = b.bytes();
        for bad in [&raw[..103], &vec![0; MAX_BLOCK_BYTES + 1][..]] {
            fs::write(&path, bad)?;
            assert!(read_blocks(&d.0, 512).is_err());
            assert_eq!(fs::read(&path)?, bad);
        }
        fs::write(&path, &raw)?;
        let wrong = d.0.join("untrusted.blk");
        fs::rename(&path, &wrong)?;
        assert!(read_blocks(&d.0, 512)
            .unwrap_err()
            .to_string()
            .contains("filename mismatch"));
        assert_eq!(fs::read(wrong)?, raw);
        Ok(())
    }

    #[test]
    fn replay_is_bounded_and_sorted_by_numeric_height() -> R<()> {
        let d = Scratch::new()?;
        let mut a = fixture()?;
        a.h.height = 1_000_000;
        let mut b = a.clone();
        b.h.height = 999_999;
        store_block(&d.0, &a)?;
        store_block(&d.0, &b)?;
        assert!(read_blocks(&d.0, 1)
            .unwrap_err()
            .to_string()
            .contains("bounded development run full"));
        let blocks = read_blocks(&d.0, 2)?;
        assert_eq!(blocks.iter().map(|b| b.h.height).collect::<Vec<_>>(), [999_999, 1_000_000]);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlink_and_directory_cannot_be_committed_records() -> R<()> {
        use std::os::unix::fs::symlink;
        let d = Scratch::new()?;
        let b = fixture()?;
        let hidden = d.0.join("uncommitted");
        fs::write(&hidden, b.bytes())?;
        let path = d.0.join(block_name(&b));
        symlink(&hidden, &path)?;
        assert!(read_blocks(&d.0, 512).is_err());
        assert!(store_block(&d.0, &b).is_err());
        assert!(fs::symlink_metadata(&path)?.file_type().is_symlink());
        fs::remove_file(&path)?;
        fs::create_dir(&path)?;
        assert!(read_blocks(&d.0, 512).is_err());
        assert!(store_block(&d.0, &b).is_err());
        assert!(path.is_dir());
        Ok(())
    }

    #[test]
    fn receipts_are_no_clobber_bounded_decimal_records() -> R<()> {
        let d = Scratch::new()?;
        let r = d.0.join("receipt");
        assert!(publish_once(&r, b"123")?);
        assert!(!publish_once(&r, b"456")?);
        assert_eq!(receipt_time(&r)?, 123);
        fs::write(&r, b"123456789012345678901")?;
        assert!(receipt_time(&r).is_err());
        fs::write(&r, b"18446744073709551616")?;
        assert!(receipt_time(&r).is_err());
        fs::write(&r, b"12x")?;
        assert!(receipt_time(&r).is_err());
        Ok(())
    }
}
