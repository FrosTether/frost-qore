//! FrostChain container, version 1.
//!
//! Wraps one block with the fingerprint of its five-minute Soundform, optional
//! signatures and optional audio. The byte layout is in
//! docs/FROSTCHAIN-CONTAINER.md.
//!
//! This is a detached format. Nothing here decides whether a block is valid:
//! only a node that checked the chain can say that. A container proves that
//! its parts belong together.
pub mod container;
pub mod flac;
pub mod opus;
pub mod sound;
pub mod verify;

pub use container::{Attachment, Codec, Container, Header, Signature};
pub use qoin_primitives::Hash;
pub use verify::{verify, Report};

pub type R<T> = Result<T, &'static str>;
