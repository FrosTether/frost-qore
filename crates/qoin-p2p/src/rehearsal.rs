//! Opt-in, local-only authenticated rehearsal peer transport. Existing FOT2
//! handshake/frames, no new cryptographic mechanism. FOT2 has not undergone
//! independent external security review; this is not production transport.
use super::{parse_fotr, setup};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};
use zeroize::Zeroizing;

pub use qoin_fotr::Identity as PeerIdentity;
const KEY_BYTES: usize = 3200;
pub const MAX_REHEARSAL_PEERS: usize = 16;
const MAX_HEIGHT: u64 = 512;

pub fn address(target: &str) -> Result<(SocketAddr, String), String> {
    let (literal, pin) =
        parse_fotr(target).ok_or("rehearsal peers require pinned fOTR addresses")?;
    let addr: SocketAddr = literal
        .parse()
        .map_err(|_| "rehearsal peer must use a literal loopback address")?;
    if !addr.ip().is_loopback() || addr.port() == 0 {
        return Err("rehearsal peer must use a nonzero loopback port".into());
    }
    Ok((addr, pin.to_ascii_lowercase()))
}

/// New gate accepts no raw command passthrough. These are the only commands
/// the node's existing follower needs; all remote mutations remain disabled.
pub fn read_command(cmd: &str) -> bool {
    cmd == "status"
        || cmd == "pool"
        || cmd.strip_prefix("get ").is_some_and(|n| {
            n.len() <= 3
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && n.parse::<u64>()
                    .is_ok_and(|height| height < MAX_HEIGHT && height.to_string() == n)
        })
}

/// Require an exact OM-REHEARSAL network status before any data is forwarded.
pub fn valid_status(status: &str) -> bool {
    let fields: Vec<_> = status.split_ascii_whitespace().collect();
    if let [label, net, height, tip, issued, work, count] = fields.as_slice() {
        *label == "OM-REHEARSAL"
            && *net == hex::encode(qoin_primitives::om::rehearsal_network())
            && tip.len() == 64
            && tip
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && issued.split_once('.').is_some_and(|(whole, fractional)| {
                !whole.is_empty()
                    && whole.len() <= 15
                    && whole.bytes().all(|b| b.is_ascii_digit())
                    && fractional.len() == 8
                    && fractional.bytes().all(|b| b.is_ascii_digit())
            })
            && work.parse::<u64>().is_ok()
            && height.parse::<u64>().is_ok_and(|h| {
                count
                    .parse::<u64>()
                    .is_ok_and(|n| h <= n && n <= MAX_HEIGHT)
            })
    } else {
        false
    }
}

/// Explicit input identity; never auto-generate or replace a key while opening
/// a node. The operator supplies a private regular file, not a wallet key.
pub fn load_identity(path: &Path) -> Result<PeerIdentity, String> {
    if !fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_file()
    {
        return Err("peer identity must be a regular, nonsymlink file".into());
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts.open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != KEY_BYTES as u64 {
        return Err("invalid peer identity file type or size".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 {
            return Err("peer identity file must not be accessible to group or others".into());
        }
    }
    let mut raw = Zeroizing::new(Vec::new());
    file.take(KEY_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    PeerIdentity::from_bytes(&raw).map_err(str::to_owned)
}

/// Explicit one-time creation. A pre-existing key or symlink is not replaced.
pub fn create_identity(path: &Path) -> Result<PeerIdentity, String> {
    let id = PeerIdentity::generate().map_err(str::to_owned)?;
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    #[cfg(not(unix))]
    return Err("explicit rehearsal identity creation requires Unix permissions".into());
    #[cfg(unix)]
    {
        let mut file = opts.open(path).map_err(|e| e.to_string())?;
        file.write_all(&id.to_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        File::open(parent)
            .and_then(|d| d.sync_all())
            .map_err(|e| e.to_string())?;
        Ok(id)
    }
}

pub fn allowlist(raw: &str) -> Result<Vec<String>, String> {
    let mut allowed = Vec::new();
    for pin in raw.split(',') {
        if pin.len() != 32 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("expected one or more 32-hex client fingerprints".into());
        }
        let pin = pin.to_ascii_lowercase();
        if allowed.contains(&pin) || allowed.len() >= MAX_REHEARSAL_PEERS {
            return Err("duplicate or too many rehearsal peers".into());
        }
        allowed.push(pin);
    }
    Ok(allowed)
}

/// Fail closed: literal loopback and pinned server, mutually authenticated
/// session, one bounded read-only command. Never fall back to plaintext.
pub fn rpc(target: &str, cmd: &str, me: &PeerIdentity) -> Result<String, String> {
    if !read_command(cmd) {
        return Err("not a rehearsal read command".into());
    }
    let (addr, pin) = address(target)?;
    let stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| e.to_string())?;
    setup(&stream).map_err(|e| e.to_string())?;
    let (mut stream, mut session) =
        qoin_fotr::connect(stream, &pin, Some(me)).map_err(str::to_owned)?;
    session
        .send(&mut stream, cmd.as_bytes())
        .map_err(str::to_owned)?;
    let plain = session.recv(&mut stream).map_err(str::to_owned)?;
    if plain.len() > 65_536 {
        return Err("oversize rehearsal reply".into());
    }
    let reply = String::from_utf8(plain).map_err(|_| "nontext rehearsal reply")?;
    if let Some(error) = reply.strip_prefix("ERR ") {
        return Err(error.into());
    }
    if cmd == "status" && !valid_status(&reply) {
        return Err("different rehearsal network".into());
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_commands_fail_closed() {
        let pin = "ab".repeat(16);
        assert!(address(&format!("fotr://127.0.0.1:1234#{pin}")).is_ok());
        for target in [
            "127.0.0.1:1234".to_owned(),
            format!("fotr://example.com:1234#{pin}"),
            format!("fotr://192.0.2.1:1234#{pin}"),
            format!("fotr://127.0.0.1:0#{pin}"),
            "fotr://127.0.0.1:1234#bad".to_owned(),
        ] {
            assert!(address(&target).is_err(), "{target}");
        }
        for command in ["status", "pool", "get 0", "get 511"] {
            assert!(read_command(command));
        }
        for command in [
            "template",
            "submit abc",
            "seal abc def",
            "finish abc def",
            "share x",
            "get 512",
            "get 01",
            "get 0\nstatus",
            "status ",
            "pool xyz",
            "balance abc",
        ] {
            assert!(!read_command(command), "{command}");
        }
        assert!(allowlist(&pin).is_ok());
        assert!(allowlist(&format!("{pin},{}", pin.to_uppercase())).is_err());
        assert!(allowlist("").is_err());
    }

    #[test]
    fn status_checks_exact_rehearsal_network_and_bounds() {
        let net = hex::encode(qoin_primitives::om::rehearsal_network());
        let valid = format!("OM-REHEARSAL {net} 0 {net} 0.00000000 0 0");
        assert!(valid_status(&valid));
        for bad in [
            valid.replace("OM-REHEARSAL", "QOIN-RC"),
            valid.replacen(&net, &"0".repeat(64), 1),
            valid.replace("0.00000000", "0."),
            format!("OM-REHEARSAL {net} 1 {net} 0.00000000 0 0"),
            format!("OM-REHEARSAL {net} 0 {net} 0.00000000 0 513"),
            valid.clone() + " extra",
        ] {
            assert!(!valid_status(&bad), "{bad}");
        }
    }

    #[test]
    fn explicit_private_identity_not_replaced() -> Result<(), String> {
        let d = std::env::temp_dir().join(format!(
            "qoin-peer-id-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&d).map_err(|e| e.to_string())?;
        let p = d.join("peer.key");
        assert!(load_identity(&p).is_err());
        let id = create_identity(&p)?;
        let pin = id.public().fingerprint();
        assert_eq!(load_identity(&p)?.public().fingerprint(), pin);
        assert!(create_identity(&p).is_err());
        assert_eq!(load_identity(&p)?.public().fingerprint(), pin);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{symlink, PermissionsExt};
            let link = d.join("alias");
            symlink(&p, &link).map_err(|e| e.to_string())?;
            assert!(load_identity(&link).is_err());
            fs::set_permissions(&p, fs::Permissions::from_mode(0o644))
                .map_err(|e| e.to_string())?;
            assert!(load_identity(&p).is_err());
        }
        fs::remove_dir_all(d).map_err(|e| e.to_string())?;
        Ok(())
    }
}
