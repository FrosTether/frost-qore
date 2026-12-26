//! `qoin-admin`: the operator's controller for one frost-qore node.
//!
//! `qoin-admin --http LISTEN NODE` serves a private web panel on a loopback
//! address. Every `/api/` route needs `Authorization: Bearer $QOIN_ADMIN_TOKEN`.
//! `qoin-admin status NODE` and `qoin-admin sync NODE PEER` do the same from a
//! shell.
//!
//! The controller holds no keys and cannot mine, sign or move coins. Its one
//! write action is "sync now": pull a configured peer's heavier chain into the
//! node, where every block goes through the node's normal validation.
use qoin_consensus::Block;
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use std::{
    env,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

const PAGE: &str = include_str!("admin.html");
/// Same bound the node and IceLynx use for a development run.
const LIMIT: u64 = 512;
const MAX_RECENT: u64 = 50;
const MIN_TOKEN: usize = 24;

type R<T> = Result<T, String>;

pub struct Config {
    pub node: String,
    pub peers: Vec<String>,
    pub icelynx: Option<String>,
    pub token: String,
}

/// The node's `status` line, field by field.
#[derive(Debug, PartialEq)]
pub struct Status {
    pub network: String,
    pub network_id: String,
    pub height: u64,
    pub tip: String,
    pub issued: String,
    pub chainwork: u64,
    pub entries: u64,
}

pub fn status(target: &str) -> R<Status> {
    parse_status(&rpc(target, "status")?)
}

pub fn parse_status(line: &str) -> R<Status> {
    let f: Vec<_> = line.split_whitespace().collect();
    if f.len() != 7
        || !matches!(
            f[0],
            "QDEV" | "QTST" | "QOIN-RC" | "OM-SHARED" | "OM-REHEARSAL"
        )
    {
        return Err("bad status".into());
    }
    let num = |s: &str| s.parse::<u64>().map_err(|_| "bad status".to_string());
    Ok(Status {
        network: f[0].into(),
        network_id: f[1].into(),
        height: num(f[2])?,
        tip: f[3].into(),
        issued: f[4].into(),
        chainwork: num(f[5])?,
        entries: num(f[6])?,
    })
}

/// QTST and QOIN-RC stay loopback only, so the controller will not sync them
/// from peers either. This mirrors the node's own rule.
fn syncable(network: &str) -> bool {
    !matches!(network, "QTST" | "QOIN-RC")
}

/// JSON string literal.
fn js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn status_json(s: &Status) -> String {
    format!(
        "{{\"network\":{},\"network_id\":{},\"height\":{},\"tip\":{},\"issued\":{},\"chainwork\":{},\"entries\":{}}}",
        js(&s.network),
        js(&s.network_id),
        s.height,
        js(&s.tip),
        js(&s.issued),
        s.chainwork,
        s.entries
    )
}

/// How a peer compares with our node.
fn relation(ours: &Status, theirs: &Status) -> &'static str {
    if ours.network_id != theirs.network_id {
        "different network"
    } else if theirs.chainwork > ours.chainwork {
        "ahead"
    } else if theirs.chainwork < ours.chainwork {
        "behind"
    } else if theirs.tip == ours.tip {
        "in sync"
    } else {
        "same work, different tip"
    }
}

fn http_health(addr: &str) -> R<()> {
    let sock = addr
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("no address")?;
    let mut s =
        TcpStream::connect_timeout(&sock, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|e| e.to_string())?;
    write!(
        s,
        "GET /healthz HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| e.to_string())?;
    let mut head = [0u8; 64];
    let n = s.read(&mut head).map_err(|e| e.to_string())?;
    let line = String::from_utf8_lossy(&head[..n]);
    if line.split_whitespace().nth(1) == Some("200") {
        Ok(())
    } else {
        Err("unhealthy".into())
    }
}

pub fn overview(cfg: &Config) -> R<String> {
    let ours = status(&cfg.node)?;
    let peers: Vec<String> = cfg
        .peers
        .iter()
        .map(|p| {
            let t = Instant::now();
            match status(p) {
                Ok(s) => format!(
                    "{{\"addr\":{},\"reachable\":true,\"ms\":{},\"relation\":{},\"status\":{}}}",
                    js(p),
                    t.elapsed().as_millis(),
                    js(relation(&ours, &s)),
                    status_json(&s)
                ),
                Err(e) => format!(
                    "{{\"addr\":{},\"reachable\":false,\"error\":{}}}",
                    js(p),
                    js(&e)
                ),
            }
        })
        .collect();
    let icelynx = match &cfg.icelynx {
        None => "null".to_owned(),
        Some(a) => match http_health(a) {
            Ok(()) => format!("{{\"addr\":{},\"healthy\":true}}", js(a)),
            Err(e) => format!(
                "{{\"addr\":{},\"healthy\":false,\"error\":{}}}",
                js(a),
                js(&e)
            ),
        },
    };
    Ok(format!(
        "{{\"node\":{},\"status\":{},\"syncable\":{},\"peers\":[{}],\"icelynx\":{}}}",
        js(&cfg.node),
        status_json(&ours),
        syncable(&ours.network),
        peers.join(","),
        icelynx
    ))
}

pub fn recent(cfg: &Config, last: u64) -> R<String> {
    let s = status(&cfg.node)?;
    let last = last.clamp(1, MAX_RECENT);
    let mut rows = Vec::new();
    for height in (s.height.saturating_sub(last)..s.height).rev() {
        let raw =
            hex::decode(rpc(&cfg.node, &format!("get {height}"))?).map_err(|e| e.to_string())?;
        let b = Block::parse(&raw).map_err(|e| e.to_string())?;
        rows.push(format!(
            "{{\"height\":{},\"id\":{},\"time\":{},\"miner\":{},\"payout\":{},\"shares\":{},\"payment\":{}}}",
            b.h.height,
            js(&hex::encode(b.h.block_id())),
            b.h.timestamp,
            js(&hex::encode(b.miner)),
            js(&display(b.payout)),
            b.shares().len(),
            b.tx.is_some()
        ));
    }
    Ok(format!(
        "{{\"height\":{},\"blocks\":[{}]}}",
        s.height,
        rows.join(",")
    ))
}

fn is_owner(q: &str) -> bool {
    q.len() == 64 && q.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Look up a 64-hex public lock, or a registered name.
pub fn lookup(cfg: &Config, q: &str) -> R<String> {
    let q = q.trim();
    let q = q.rsplit(':').next().unwrap_or(q); // accept Qoin.me's QME1:M:1337:<lock>
    let (owner, name) = if is_owner(q) {
        let handle = rpc(&cfg.node, &format!("handle {q}"))?;
        (q.to_ascii_lowercase(), (handle != "-").then_some(handle))
    } else if !q.is_empty()
        && q.len() <= 64
        && q.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    {
        (rpc(&cfg.node, &format!("resolve {q}"))?, Some(q.to_owned()))
    } else {
        return Err("enter a 64-hex public lock or a registered name".into());
    };
    let balance = rpc(&cfg.node, &format!("balance {owner}"))?;
    let field = |k: &str| {
        balance
            .split_whitespace()
            .find_map(|kv| kv.strip_prefix(k).and_then(|v| v.strip_prefix('=')))
            .unwrap_or("?")
            .to_owned()
    };
    let coins = rpc(&cfg.node, &format!("coins {owner}"))?;
    let coins: Vec<String> = coins
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<_> = l.split_whitespace().collect();
            let atoms = f.get(1)?.parse::<u64>().ok()?;
            Some(format!(
                "{{\"id\":{},\"amount\":{},\"unlock\":{}}}",
                js(f[0]),
                js(&display(atoms)),
                f.get(2)?.parse::<u64>().ok()?
            ))
        })
        .collect();
    Ok(format!(
        "{{\"owner\":{},\"name\":{},\"available\":{},\"immature\":{},\"coins\":[{}]}}",
        js(&owner),
        name.map_or("null".into(), |n| js(&n)),
        js(&field("available")),
        js(&field("immature")),
        coins.join(",")
    ))
}

/// Pull a heavier chain from `peer` into the node. Same steps as the node's
/// own peer follower; the node validates every block it is given.
pub fn sync(node: &str, peer: &str) -> R<String> {
    let ours = status(node)?;
    if !syncable(&ours.network) {
        return Err(format!(
            "{} stays loopback only and does not sync from peers",
            ours.network
        ));
    }
    let theirs = status(peer)?;
    if ours.network_id != theirs.network_id {
        return Err("peer is on a different network".into());
    }
    if theirs.chainwork <= ours.chainwork {
        return Ok(format!(
            "nothing to do: peer is {}",
            relation(&ours, &theirs)
        ));
    }
    if theirs.height > LIMIT {
        return Err("peer outside the bounded run".into());
    }
    let mut added = 0;
    for n in 0..theirs.height {
        let block = rpc(peer, &format!("get {n}"))?;
        if block.len() > 2 * 5551 || !block.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("bad block from peer at height {n}"));
        }
        match rpc(node, &format!("submit {block}")) {
            Ok(_) => added += 1,
            Err(e) if e == "duplicate block" => {}
            Err(e) => return Err(format!("height {n}: {e}")),
        }
    }
    let now = status(node)?;
    Ok(format!(
        "added {added} blocks; node height {} chainwork {}",
        now.height, now.chainwork
    ))
}

/// Constant-time token check.
fn authorized(header: Option<&str>, token: &str) -> bool {
    let Some(given) = header.and_then(|h| h.strip_prefix("Bearer ")) else {
        return false;
    };
    let (a, b) = (given.trim().as_bytes(), token.as_bytes());
    let mut diff = a.len() ^ b.len();
    for (i, t) in b.iter().enumerate() {
        diff |= (a.get(i).copied().unwrap_or(0) ^ t) as usize;
    }
    diff == 0
}

fn query(q: &str, key: &str) -> Option<String> {
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| unescape(v))
    })
}

fn unescape(s: &str) -> String {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let pair = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(pair, 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct Reply {
    pub code: &'static str,
    pub kind: &'static str,
    pub body: String,
}

fn json(r: R<String>) -> Reply {
    match r {
        Ok(body) => Reply {
            code: "200 OK",
            kind: "application/json",
            body,
        },
        Err(e) => Reply {
            code: "502 Bad Gateway",
            kind: "application/json",
            body: format!("{{\"error\":{}}}", js(&e)),
        },
    }
}

fn plain(code: &'static str, body: &str) -> Reply {
    Reply {
        code,
        kind: "text/plain",
        body: body.into(),
    }
}

/// Route one request. `auth` is the raw Authorization header value.
pub fn route(cfg: &Config, method: &str, target: &str, auth: Option<&str>) -> Reply {
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    match (method, path) {
        ("GET", "/" | "/index.html") => Reply {
            code: "200 OK",
            kind: "text/html; charset=utf-8",
            body: PAGE.into(),
        },
        ("GET", "/healthz") => plain("200 OK", "ok"),
        (_, p) if p.starts_with("/api/") && !authorized(auth, &cfg.token) => {
            plain("401 Unauthorized", "missing or wrong admin token")
        }
        ("GET", "/api/overview") => json(overview(cfg)),
        ("GET", "/api/blocks") => {
            let last = query(q, "last").and_then(|v| v.parse().ok()).unwrap_or(10);
            json(recent(cfg, last))
        }
        ("GET", "/api/lookup") => json(lookup(cfg, &query(q, "q").unwrap_or_default())),
        ("POST", "/api/sync") => {
            let peer = query(q, "peer").unwrap_or_default();
            // Only peers the operator configured: the panel is not a way to
            // make the node connect to arbitrary hosts.
            if !cfg.peers.contains(&peer) {
                return plain("400 Bad Request", "not a configured peer");
            }
            json(sync(&cfg.node, &peer).map(|m| format!("{{\"result\":{}}}", js(&m))))
        }
        (_, "/api/overview" | "/api/blocks" | "/api/lookup" | "/api/sync") => {
            plain("405 Method Not Allowed", "method not allowed")
        }
        _ => plain("404 Not Found", "not found"),
    }
}

fn respond(mut s: TcpStream, cfg: &Config) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    let mut buf = vec![0u8; 8192];
    let mut n = 0;
    while n < buf.len() {
        match s.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
        if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..n]);
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split_whitespace();
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or("/"));
    let auth = lines.find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.eq_ignore_ascii_case("authorization").then(|| v.trim())
    });
    let r = route(cfg, method, target, auth);
    let _ = write!(
        s,
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n{}",
        r.code,
        r.kind,
        r.body.len(),
        r.body
    );
}

pub fn bind(listen: &str) -> R<TcpListener> {
    let addr: SocketAddr = listen
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("no listen address")?;
    if !addr.ip().is_loopback() {
        return Err("the admin panel listens on loopback only; reach it over an SSH tunnel or an authenticated proxy".into());
    }
    TcpListener::bind(addr).map_err(|e| e.to_string())
}

pub fn serve(server: TcpListener, cfg: Config) -> R<()> {
    for stream in server.incoming().flatten() {
        respond(stream, &cfg);
    }
    Ok(())
}

fn peers_from_env() -> Vec<String> {
    env::var("QOIN_PEERS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

const USAGE: &str = "qoin-admin --http LISTEN NODE | qoin-admin status NODE | qoin-admin sync NODE PEER\n\
    env: QOIN_ADMIN_TOKEN (required for --http, at least 24 characters), QOIN_PEERS=host:port,..., QOIN_ICELYNX=host:port";

fn main() -> R<()> {
    let a: Vec<_> = env::args().collect();
    match a
        .iter()
        .skip(1)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--http", listen, node] => {
            let token = env::var("QOIN_ADMIN_TOKEN").unwrap_or_default();
            if token.len() < MIN_TOKEN {
                return Err(format!("set QOIN_ADMIN_TOKEN to at least {MIN_TOKEN} characters, e.g. `openssl rand -hex 24`"));
            }
            let cfg = Config {
                node: (*node).into(),
                peers: peers_from_env(),
                icelynx: env::var("QOIN_ICELYNX").ok().filter(|s| !s.is_empty()),
                token,
            };
            let server = bind(listen)?;
            println!(
                "qoin-admin on http://{} controlling node {} ({} peers)",
                server.local_addr().map_err(|e| e.to_string())?,
                cfg.node,
                cfg.peers.len()
            );
            serve(server, cfg)
        }
        ["status", node] => {
            let cfg = Config {
                node: (*node).into(),
                peers: peers_from_env(),
                icelynx: None,
                token: String::new(),
            };
            let s = status(node)?;
            println!(
                "{} height={} tip={} issued={} chainwork={}",
                s.network, s.height, s.tip, s.issued, s.chainwork
            );
            for p in &cfg.peers {
                match status(p) {
                    Ok(t) => println!(
                        "peer {p}: {} height={} chainwork={}",
                        relation(&s, &t),
                        t.height,
                        t.chainwork
                    ),
                    Err(e) => println!("peer {p}: unreachable ({e})"),
                }
            }
            Ok(())
        }
        ["sync", node, peer] => {
            println!("{}", sync(node, peer)?);
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
mod tests;
