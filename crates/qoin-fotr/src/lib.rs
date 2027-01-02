//! fOTR v2: an off-the-record channel for FrostQore that is post-quantum,
//! forward-secret and deniable.
//!
//! * Two suites that never mix: ML-KEM-1024 + X25519 (`FOT2`, what nodes speak)
//!   and ML-KEM-768 + X25519 (`FOT7`, lighter, for phones). Each has its own frame
//!   magic and hash domain, so a fingerprint names its suite. Whoever pins a peer
//!   has chosen the suite, and nobody in between can talk them down.
//! * Handshake: ML-KEM + X25519. The server is authenticated by
//!   decapsulating to its long-term key; a client may stay anonymous or prove
//!   its own long-term key the same way. No signatures anywhere, so a
//!   transcript proves nothing to a third party (deniable, as in OTR).
//! * Every message has its own key from a one-way hash chain, deleted after use
//!   (forward secrecy per message).
//! * Each time a side speaks after hearing from the other, it runs a fresh
//!   ML-KEM + X25519 ratchet step, so a stolen session heals
//!   (post-compromise security), and it publishes the MAC keys of messages it
//!   already checked, so old messages become forgeable by anyone (OTR's
//!   revealed MAC keys).
//! * Plaintext is padded to 256-byte buckets to hide its length.
//!
//! The design follows OTRv4 (DAKE, double ratchet, revealed MAC keys) and
//! Signal's PQXDH / ML-KEM ratchet work, with ML-KEM-1024 in the place of
//! OTRv4's classical DH. It has not had an outside review.

/// ML-KEM-1024 + X25519, frames marked `FOT2`.
pub mod mlkem1024 {
    use fips203::ml_kem_1024 as kem;
    pub const EK: usize = 1568;
    pub const CT: usize = 1568;
    const DK: usize = 3168;
    const MAGIC: &[u8; 4] = b"FOT2";
    const DOMAIN: &[u8] = b"FOTR2/";
    include!("suite.rs");
}
/// ML-KEM-768 + X25519, frames marked `FOT7`.
pub mod mlkem768 {
    use fips203::ml_kem_768 as kem;
    pub const EK: usize = 1184;
    pub const CT: usize = 1088;
    const DK: usize = 2400;
    const MAGIC: &[u8; 4] = b"FOT7";
    const DOMAIN: &[u8] = b"FOTR2-768/";
    include!("suite.rs");
}
pub use mlkem1024::*;

/// Candidate format discriminator only. A prefix does not authenticate a peer,
/// authorize a downgrade, or turn one codec into another. In particular,
/// RIFF/WAVE and Ogg/FLAC carriers require their own explicit decoders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireProfile {
    Fotr2Session,
    Fotr2Session768,
    FrozenLsg1,
    FrozenIce1,
    Fotr1KeyContainer,
    Unknown,
}

impl WireProfile {
    /// Stable cross-stack label; not an authenticated negotiation value.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Fotr2Session => "fotr2-session",
            Self::Fotr2Session768 => "fotr2-session-768",
            Self::FrozenLsg1 => "frozen-lsg1",
            Self::FrozenIce1 => "frozen-ice1",
            Self::Fotr1KeyContainer => "fotr1-key-container",
            Self::Unknown => "unknown",
        }
    }
}

pub fn identify_wire_profile(bytes: &[u8]) -> WireProfile {
    if bytes.starts_with(b"FOT2") {
        WireProfile::Fotr2Session
    } else if bytes.starts_with(b"FOT7") {
        WireProfile::Fotr2Session768
    } else if bytes.starts_with(b"LSG1") {
        WireProfile::FrozenLsg1
    } else if bytes.starts_with(b"ICE\x01\x01") {
        WireProfile::FrozenIce1
    } else if bytes.starts_with(b"FOTR\x01\x01\x01") {
        WireProfile::Fotr1KeyContainer
    } else {
        WireProfile::Unknown
    }
}


#[test]
fn suites_never_mix() {
    use std::os::unix::net::UnixStream;
    let server = mlkem768::Identity::generate().unwrap();
    let pin = server.public().fingerprint();
    let (a, b) = UnixStream::pair().unwrap();
    let t = std::thread::spawn(move || mlkem768::accept(b, &server).is_err());
    assert!(connect(a, &pin, None).is_err());
    assert!(t.join().unwrap());
}
