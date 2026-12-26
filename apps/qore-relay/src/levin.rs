//! Levin, the frame format of CryptoNote's peer-to-peer protocol: a 33-byte
//! little-endian header, then the body.
use std::io::{ErrorKind, Read, Result, Write};

const SIGNATURE: u64 = 0x0101_0101_0101_2101;
const VERSION: u32 = 1;
const REQUEST: u32 = 1;
const RESPONSE: u32 = 2;
/// The largest body either side accepts.
pub const LIMIT: usize = 4 * 1024 * 1024;

// The first two are CryptoNote's own numbers. The rest take its protocol range.
pub const HANDSHAKE: u32 = 1001;
pub const TIMED_SYNC: u32 = 1002;
pub const NEW_MESSAGES: u32 = 2002;
pub const SCAN: u32 = 2004;
pub const FETCH: u32 = 2005;
pub const SUBSCRIBE: u32 = 2006;
pub const NEW_HEADERS: u32 = 2007;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub command: u32,
    /// The sender waits for a response to this frame.
    pub wants_reply: bool,
    pub is_reply: bool,
    pub body: Vec<u8>,
}

impl Frame {
    pub fn request(command: u32, body: Vec<u8>) -> Self {
        Self { command, wants_reply: true, is_reply: false, body }
    }
    pub fn notify(command: u32, body: Vec<u8>) -> Self {
        Self { command, wants_reply: false, is_reply: false, body }
    }
    pub fn reply(command: u32, body: Vec<u8>) -> Self {
        Self { command, wants_reply: false, is_reply: true, body }
    }

    pub fn write(&self, mut out: impl Write) -> Result<()> {
        if self.body.len() > LIMIT {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut b = Vec::with_capacity(33 + self.body.len());
        b.extend(SIGNATURE.to_le_bytes());
        b.extend((self.body.len() as u64).to_le_bytes());
        b.push(self.wants_reply as u8);
        b.extend(self.command.to_le_bytes());
        b.extend(0i32.to_le_bytes());
        b.extend((if self.is_reply { RESPONSE } else { REQUEST }).to_le_bytes());
        b.extend(VERSION.to_le_bytes());
        b.extend(&self.body);
        out.write_all(&b)
    }

    pub fn read(mut input: impl Read) -> Result<Self> {
        let mut h = [0u8; 33];
        input.read_exact(&mut h)?;
        let u32_at = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        let len = u64::from_le_bytes(h[8..16].try_into().unwrap());
        let flags = u32_at(25);
        if u64::from_le_bytes(h[..8].try_into().unwrap()) != SIGNATURE
            || len > LIMIT as u64
            || h[16] > 1
            || !(flags == REQUEST || flags == RESPONSE)
            || u32_at(29) != VERSION
        {
            return Err(ErrorKind::InvalidData.into());
        }
        // Grows as bytes arrive, so a header alone can't claim memory.
        let mut body = Vec::new();
        input.take(len).read_to_end(&mut body)?;
        if body.len() as u64 != len {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        Ok(Self { command: u32_at(17), wants_reply: h[16] == 1, is_reply: flags == RESPONSE, body })
    }
}

/// Reads fixed-size fields off the front of a body.
pub struct Fields<'a>(pub &'a [u8]);
impl<'a> Fields<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.0.len() {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    pub fn u8(&mut self) -> Option<u8> { Some(self.take(1)?[0]) }
    pub fn u16(&mut self) -> Option<u16> { Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?)) }
    pub fn u32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?)) }
    pub fn u64(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_reject_damage() {
        let f = Frame::request(SCAN, vec![7; 100]);
        let mut b = vec![];
        f.write(&mut b).unwrap();
        // Byte for byte what a CryptoNote node calls a bucket header.
        assert_eq!(&b[..8], &[0x01, 0x21, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01]);
        assert_eq!(b.len(), 133);
        assert_eq!(Frame::read(&b[..]).unwrap(), f);
        for n in 0..b.len() {
            assert!(Frame::read(&b[..n]).is_err());
        }
        for i in [0, 14, 16, 25, 29] {
            let mut bad = b.clone();
            bad[i] ^= 0x40;
            assert!(Frame::read(&bad[..]).is_err(), "byte {i}");
        }
    }
}
