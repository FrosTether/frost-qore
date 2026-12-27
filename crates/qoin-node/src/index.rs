//! What a node remembers about a long chain besides the blocks: the best chain
//! by height, which ledger states are still in memory, and which stored blocks
//! were already verified in full.
use super::R;
use qoin_consensus::Block;
use qoin_primitives::{hash, Hash};
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::Write,
    path::Path,
};

/// Ledger states kept in memory, newest first in. At five minutes a block this
/// is about three and a half days, far more than an ordinary reorganisation.
/// An older state is rebuilt only for a configured peer with more work.
pub const KEEP: usize = 1024;
/// Verified blocks, one line each. Rename it with any change to the block rules,
/// so blocks accepted under the old rules are checked again. Deleting the file
/// is always safe: the next start verifies every block from scratch.
const VERIFIED: &str = "verified-1";

pub struct Index {
    /// Block ids of the best chain, by height.
    pub best: Vec<Hash>,
    /// Blocks whose state is in memory, oldest first.
    pub kept: VecDeque<Hash>,
    pub keep: usize,
    verified: HashMap<Hash, (Hash, Hash)>,
}
impl Default for Index {
    fn default() -> Self {
        Self { best: Vec::new(), kept: VecDeque::new(), keep: KEEP, verified: HashMap::new() }
    }
}

fn digest(b: &Block) -> Hash {
    hash(&[b"QOIN_NODE_VERIFIED", &b.bytes()])
}

impl Index {
    /// A missing file, or a line cut short by a crash, only means those blocks
    /// are verified again.
    pub fn load(&mut self, dir: &Path) -> R<()> {
        let path = dir.join(VERIFIED);
        if !path.try_exists()? {
            return Ok(());
        }
        let field = |s: Option<&str>| s.and_then(|s| hex::decode(s).ok()).and_then(|b| Hash::try_from(b).ok());
        for line in String::from_utf8_lossy(&fs::read(path)?).lines() {
            let mut f = line.split(' ');
            if let (Some(id), Some(bytes), Some(tape), None) = (field(f.next()), field(f.next()), field(f.next()), f.next()) {
                self.verified.insert(id, (bytes, tape));
            }
        }
        Ok(())
    }
    /// The block's tape record, if these exact bytes were verified before.
    pub fn known(&mut self, id: &Hash, b: &Block) -> Option<Hash> {
        self.verified.remove(id).filter(|(bytes, _)| *bytes == digest(b)).map(|(_, tape)| tape)
    }
    /// Note that a stored block passed every check. The leading newline keeps a
    /// line that a crash cut short from spoiling this one.
    pub fn note(&self, dir: &Path, id: &Hash, b: &Block, tape: &Hash) -> R<()> {
        let mut file: File = OpenOptions::new().create(true).append(true).open(dir.join(VERIFIED))?;
        let line = format!("\n{} {} {}", hex::encode(id), hex::encode(digest(b)), hex::encode(tape));
        file.write_all(line.as_bytes())?;
        Ok(())
    }
}
