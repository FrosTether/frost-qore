//! Durable block store: one redb file per network. A block, its tape record
//! and its admission time land in one transaction, synced to disk before the
//! chain in memory moves. A crash leaves either the whole record or none of it.
use super::R;
use qoin_consensus::{Block, MAX_BLOCK_BYTES};
use qoin_primitives::{hash, Hash};
use redb::{Database, ReadableTable, TableDefinition};
use std::path::{Path, PathBuf};

/// (height, block id) -> tape | digest | admitted | block bytes
const BLOCKS: TableDefinition<(u64, &[u8; 32]), &[u8]> = TableDefinition::new("blocks");
const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
/// Raise this with any change to the block rules. Blocks accepted under the
/// old rules are then verified in full again when the node starts.
const RULES: u64 = 1;
const HEAD: usize = 72;
pub const FILE: &str = "chain.redb";

pub struct Record {
    pub block: Block,
    pub tape: Hash,
    /// When this node accepted the block, or the header time for a relayed one.
    pub admitted: u64,
}
pub struct Store {
    db: Database,
    /// Stored blocks were verified under the current rules.
    pub trusted: bool,
}

fn digest(height: u64, tape: &Hash, admitted: u64, raw: &[u8]) -> Hash {
    hash(&[b"QOIN_NODE_STORE_V1", &height.to_le_bytes(), tape, &admitted.to_le_bytes(), raw])
}

impl Store {
    pub fn open(dir: &Path) -> R<Self> {
        let db = Database::create(dir.join(FILE))?;
        let tx = db.begin_write()?;
        let trusted = {
            let blocks = tx.open_table(BLOCKS)?;
            let mut meta = tx.open_table(META)?;
            let rules = meta.get("rules")?.map(|v| v.value());
            if rules.is_none() && blocks.first()?.is_none() {
                meta.insert("rules", RULES)?;
                true
            } else {
                rules == Some(RULES)
            }
        };
        tx.commit()?;
        Ok(Self { db, trusted })
    }
    /// Every stored block passed the current rules, so the next start may skip proof of work.
    pub fn trust(&mut self) -> R<()> {
        if !self.trusted {
            let tx = self.db.begin_write()?;
            tx.open_table(META)?.insert("rules", RULES)?;
            tx.commit()?;
            self.trusted = true;
        }
        Ok(())
    }
    pub fn put(&self, id: &Hash, r: &Record) -> R<()> {
        let raw = r.block.bytes();
        let height = r.block.h.height;
        let mut row = Vec::with_capacity(HEAD + raw.len());
        row.extend_from_slice(&r.tape);
        row.extend_from_slice(&digest(height, &r.tape, r.admitted, &raw));
        row.extend_from_slice(&r.admitted.to_le_bytes());
        row.extend_from_slice(&raw);
        let tx = self.db.begin_write()?;
        tx.open_table(BLOCKS)?.insert((height, id), row.as_slice())?;
        // redb syncs the file before commit returns.
        tx.commit()?;
        Ok(())
    }
    /// A damaged row is an error, never a silently different block.
    pub fn get(&self, height: u64, id: &Hash) -> R<Record> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(BLOCKS)?;
        let row = table.get((height, id))?.ok_or("block missing from the store")?;
        let row = row.value();
        if row.len() <= HEAD || row.len() > HEAD + MAX_BLOCK_BYTES {
            return Err(format!("damaged store record at height {height}").into());
        }
        let tape: Hash = row[..32].try_into().unwrap();
        let admitted = u64::from_le_bytes(row[64..HEAD].try_into().unwrap());
        let raw = &row[HEAD..];
        if digest(height, &tape, admitted, raw) != row[32..64] {
            return Err(format!("damaged store record at height {height}").into());
        }
        let block = Block::parse(raw)?;
        if block.h.block_id() != *id || block.h.height != height {
            return Err(format!("wrong block in the store at height {height}").into());
        }
        Ok(Record { block, tape, admitted })
    }
    /// Keys only, parents before children, so loading never holds every block.
    pub fn keys(&self) -> R<Vec<(u64, Hash)>> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(BLOCKS)?;
        let mut keys = Vec::new();
        for row in table.iter()? {
            let (key, _) = row?;
            let (height, id) = key.value();
            keys.push((height, *id));
        }
        Ok(keys)
    }
    /// Write one file per block, for the Python checkers. Existing files stay.
    pub fn export(&self, out: &Path) -> R<usize> {
        std::fs::create_dir_all(out)?;
        let keys = self.keys()?;
        for (height, id) in &keys {
            let path = out.join(format!("{height:06}-{}.blk", hex::encode(id)));
            std::io::Write::write_all(&mut std::fs::File::create_new(path)?, &self.get(*height, id)?.block.bytes())?;
        }
        Ok(keys.len())
    }
}

/// Block files written by nodes before the database, parents first. They are
/// read once, verified in full, and left where they are.
pub fn old_files(dir: &Path) -> R<Vec<Block>> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for f in std::fs::read_dir(dir)? {
        let p = f?.path();
        if p.extension().is_some_and(|e| e == "blk") {
            paths.push(p);
        }
    }
    // Names gain a digit past a million blocks.
    paths.sort_by_key(|p| (p.as_os_str().len(), p.clone()));
    let mut blocks = Vec::new();
    for p in paths {
        let meta = std::fs::symlink_metadata(&p)?;
        if !meta.is_file() || meta.len() > MAX_BLOCK_BYTES as u64 {
            return Err("oversize or irregular block file".into());
        }
        let b = Block::parse(&std::fs::read(&p)?)?;
        let name = format!("{:06}-{}.blk", b.h.height, hex::encode(b.h.block_id()));
        if p.file_name().and_then(|n| n.to_str()) != Some(name.as_str()) {
            return Err("block filename mismatch".into());
        }
        blocks.push(b);
    }
    Ok(blocks)
}
