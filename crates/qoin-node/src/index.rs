//! What a node keeps in memory about a long chain: the best chain by height
//! and which blocks still have their ledger state loaded.
use qoin_primitives::Hash;
use std::collections::VecDeque;

/// Ledger states kept in memory, newest first in. At five minutes a block this
/// is about three and a half days, far more than an ordinary reorganisation.
/// An older state is rebuilt only for a configured peer with more work.
pub const KEEP: usize = 1024;

pub struct Index {
    /// Block ids of the best chain, by height.
    pub best: Vec<Hash>,
    /// Blocks whose state is in memory, oldest first.
    pub kept: VecDeque<Hash>,
    pub keep: usize,
}
impl Default for Index {
    fn default() -> Self {
        Self { best: Vec::new(), kept: VecDeque::new(), keep: KEEP }
    }
}
