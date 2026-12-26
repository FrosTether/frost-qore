//! Carries sealed chat messages between phones, node to node, the way
//! CryptoNote nodes carry transactions: Levin frames, an unordered pool that
//! every node floods to the others, and one-time addresses that only the
//! receiver can recognise. It runs beside a FrostQore node and shares nothing
//! with it: no message touches a block, and consensus is unchanged.
//! See docs/RELAY.md.
pub mod levin;
pub mod message;
pub mod node;
pub mod pool;
