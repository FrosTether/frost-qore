//! Length-prefixed QDEV messages. The node's loopback port takes every
//! command; its optional public port takes only read, relay and share commands.
use std::{
    io::{ErrorKind, Read, Result, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs},
    time::Duration,
};
/// Where to send a request: a bare port means this machine, or HOST:PORT.
pub trait Target {
    fn addr(&self) -> Result<SocketAddr>;
}
impl Target for u16 {
    fn addr(&self) -> Result<SocketAddr> {
        Ok((Ipv4Addr::LOCALHOST, *self).into())
    }
}
impl Target for &str {
    fn addr(&self) -> Result<SocketAddr> {
        if let Ok(port) = self.parse::<u16>() {
            return port.addr();
        }
        self.to_socket_addrs()?
            .next()
            .ok_or_else(|| ErrorKind::AddrNotAvailable.into())
    }
}
impl Target for &String {
    fn addr(&self) -> Result<SocketAddr> {
        self.as_str().addr()
    }
}
const LIMIT: usize = 65536;
pub fn read(mut stream: impl Read) -> Result<String> {
    let mut head = [0; 8];
    stream.read_exact(&mut head)?;
    let n = u32::from_be_bytes(head[4..].try_into().unwrap()) as usize;
    if &head[..4] != b"QDEV" || n == 0 || n > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut buf = vec![0; n];
    stream.read_exact(&mut buf)?;
    String::from_utf8(buf).map_err(|_| ErrorKind::InvalidData.into())
}
pub fn send(mut stream: impl Write, s: &str) -> Result<()> {
    if s.is_empty() || s.len() > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    stream.write_all(b"QDEV")?;
    stream.write_all(&(s.len() as u32).to_be_bytes())?;
    stream.write_all(s.as_bytes())
}
pub fn setup(stream: &TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))
}
pub fn rpc(target: impl Target, cmd: &str) -> std::result::Result<String, String> {
    let go = || -> Result<String> {
        let mut s = TcpStream::connect_timeout(&target.addr()?, Duration::from_secs(5))?;
        setup(&s)?;
        send(&mut s, cmd)?;
        read(s)
    };
    let r = go().map_err(|e| e.to_string())?;
    match r.strip_prefix("ERR ") {
        Some(e) => Err(e.to_string()),
        None => Ok(r),
    }
}
#[test]
fn malformed() {
    let mut v = vec![];
    send(&mut v, "status").unwrap();
    for n in 0..v.len() {
        assert!(read(&v[..n]).is_err())
    }
    assert_eq!(read(&v[..]).unwrap(), "status");
    v[0] = 0;
    assert!(read(&v[..]).is_err());
    assert!(read(&b"QDEV\xff\xff\xff\xff"[..]).is_err())
}

#[test]
fn mutation_sweep() {
    // Reproducible malformed lengths, magic and invalid UTF-8. No network.
    let mut x = 7u32;
    for len in 0..4096 {
        let mut v = vec![0u8; len + 8];
        for b in &mut v {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *b = x as u8;
        }
        v[..4].copy_from_slice(b"QDEV");
        if len % 2 == 0 {
            v[4..8].copy_from_slice(&(len as u32 + 1).to_be_bytes())
        }
        if let Ok(msg) = read(v.as_slice()) {
            let mut encoded = vec![];
            send(&mut encoded, &msg).unwrap();
            assert!(v.starts_with(&encoded))
        }
    }
}
