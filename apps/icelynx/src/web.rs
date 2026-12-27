//! `icelynx --http LISTEN NODE`: a read-only web view of a node's chain.
//! Every block is replayed and verified before it is shown. Nothing here mines,
//! relays or signs, and the only routes are `/`, `/api/chain` and `/healthz`.
use qoin_consensus::{parse_hash, Block, State, Verifier};
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};

const PAGE: &str = include_str!("icelynx.html");
const OBSERVATORY: &str = include_str!("icelynxer.html");

fn esc(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || "-_. =:".contains(*c)).collect()
}

fn chain_json(node: &str) -> Result<String, Box<dyn std::error::Error>> {
    let status = rpc(node, "status")?;
    let f: Vec<_> = status.split_whitespace().collect();
    if f.len() != 7 {
        return Err("bad status".into());
    }
    let net = parse_hash(f[1])?;
    let count: u64 = f[2].parse()?;
    if count > 512 {
        return Err("outside the bounded run".into());
    }
    let mut state = State::new(net);
    let mut verifier = Verifier::default();
    let mut tape = [0u8; 32];
    let mut blocks = Vec::new();
    for height in 0..count {
        let b = Block::parse(&hex::decode(rpc(node, &format!("get {height}"))?)?)?;
        let next = state.verify(&b, &mut verifier)?;
        tape = qoin_primitives::tape_b::record(&b.wave_seed(), &tape).1;
        let shared = qoin_consensus::shared_network(net);
        let mut owners = vec![b.miner];
        owners.extend(b.shares().iter().map(|s| s.owner));
        owners.sort_unstable();
        owners.dedup();
        let split: Vec<String> = if shared {
            owners
                .iter()
                .filter_map(|o| next.coins.get(&b.reward_id(*o)).map(|c| (o, c.value)))
                .map(|(o, v)| format!("{{\"owner\":\"{}\",\"amount\":\"{}\"}}", hex::encode(o), display(v)))
                .collect()
        } else {
            vec![format!("{{\"owner\":\"{}\",\"amount\":\"{}\"}}", hex::encode(b.miner), display(b.payout))]
        };
        let shares: Vec<String> = b.shares().iter().map(|s| format!("\"{}\"", hex::encode(s.owner))).collect();
        blocks.push(format!(
            "{{\"height\":{height},\"id\":\"{}\",\"time\":{},\"miner\":\"{}\",\"payout\":\"{}\",\"shares\":[{}],\"split\":[{}],\"tape\":\"{}\",\"seed\":\"{}\"}}",
            hex::encode(b.h.block_id()),
            b.h.timestamp,
            hex::encode(b.miner),
            display(b.payout),
            shares.join(","),
            split.join(","),
            hex::encode(tape),
            hex::encode(b.wave_seed()),
        ));
        state = next;
    }
    if hex::encode(state.parent) != f[3] || display(state.issued) != f[4] {
        return Err("node state does not match the replayed chain".into());
    }
    Ok(format!(
        "{{\"network\":\"{}\",\"network_id\":\"{}\",\"height\":{count},\"tip\":\"{}\",\"issued\":\"{}\",\"verified\":true,\"blocks\":[{}]}}",
        esc(f[0]),
        f[1],
        f[3],
        f[4],
        blocks.join(",")
    ))
}

pub fn serve(listen: &str, node: &str) -> Result<(), Box<dyn std::error::Error>> {
    let server = TcpListener::bind(listen)?;
    println!("Frost.it explorer on http://{} reading {node}", server.local_addr()?);
    let mut cache: Option<(Instant, Result<String, String>)> = None;
    for stream in server.incoming() {
        let Ok(mut s) = stream else { continue };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
        let mut buf = [0u8; 2048];
        let n = s.read(&mut buf).unwrap_or(0);
        let head = String::from_utf8_lossy(&buf[..n]);
        let path = head.split_whitespace().nth(1).unwrap_or("/");
        let (code, kind, body) = match path {
            "/" | "/index.html" => ("200 OK", "text/html; charset=utf-8", PAGE.to_owned()),
            "/icelynxer" | "/icelynxer.html" => ("200 OK", "text/html; charset=utf-8", OBSERVATORY.to_owned()),
            "/healthz" => ("200 OK", "text/plain", "ok".to_owned()),
            "/api/chain" => {
                let fresh = cache.as_ref().is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(15));
                if !fresh {
                    cache = Some((Instant::now(), chain_json(node).map_err(|e| e.to_string())));
                }
                match &cache.as_ref().unwrap().1 {
                    Ok(j) => ("200 OK", "application/json", j.clone()),
                    Err(e) => ("503 Service Unavailable", "application/json", format!("{{\"error\":\"{}\"}}", esc(e))),
                }
            }
            _ => ("404 Not Found", "text/plain", "not found".to_owned()),
        };
        let _ = write!(
            s,
            "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }
    Ok(())
}
