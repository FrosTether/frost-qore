//! `icelynx --http LISTEN NODE`: a read-only web view of a node's chain.
//! Every block is replayed and verified once before it is shown. Nothing here mines,
//! relays or signs, and the only routes are `/`, `/api/chain` and `/healthz`.
use qoin_consensus::{parse_hash, Block, State, Verifier};
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use qoin_primitives::Hash;
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const PAGE: &str = include_str!("icelynx.html");

fn esc(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || "-_. =:".contains(*c)).collect()
}

/// Newest blocks shown, a day's worth. A reorganisation no deeper than this only
/// replays the blocks that changed.
const SHOWN: usize = 288;

type R<T> = Result<T, Box<dyn std::error::Error>>;
type Shared = Arc<Mutex<Result<String, String>>>;

struct Step {
    raw: String,
    json: String,
    state: State,
    tape: Hash,
}
/// The verified chain so far. Each block is checked once, not once per visitor.
#[derive(Default)]
struct Replay {
    net: Hash,
    steps: VecDeque<Step>,
    verifier: Verifier,
}

impl Replay {
    fn update(&mut self, node: &str, page: &Shared) -> R<String> {
        let status = rpc(node, "status")?;
        let f: Vec<_> = status.split_whitespace().collect();
        if f.len() != 7 {
            return Err("bad status".into());
        }
        let net = parse_hash(f[1])?;
        let count: u64 = f[2].parse()?;
        if net != self.net {
            self.net = net;
            self.steps.clear();
        }
        // Step back past blocks the node no longer has on its best chain.
        while let Some(last) = self.steps.back() {
            let height = last.state.next - 1;
            if height < count && rpc(node, &format!("get {height}"))? == last.raw {
                break;
            }
            self.steps.pop_back();
        }
        let start = self.steps.back().map_or(0, |s| s.state.next);
        for height in start..count {
            if height > start && height % 10 == 0 {
                *page.lock().unwrap() = Err(format!("checking block {height} of {count}"));
            }
            self.add(rpc(node, &format!("get {height}"))?)?;
        }
        let state = self.steps.back().map_or_else(|| State::new(net), |s| s.state.clone());
        if hex::encode(state.parent) != f[3] || display(state.issued) != f[4] {
            return Err("node state does not match the replayed chain".into());
        }
        let blocks: Vec<_> = self.steps.iter().map(|s| s.json.as_str()).collect();
        Ok(format!(
            "{{\"network\":\"{}\",\"network_id\":\"{}\",\"height\":{count},\"tip\":\"{}\",\"issued\":\"{}\",\"verified\":true,\"blocks\":[{}]}}",
            esc(f[0]),
            f[1],
            f[3],
            f[4],
            blocks.join(",")
        ))
    }
    fn add(&mut self, raw: String) -> R<()> {
        let net = self.net;
        let (state, tape) = self.steps.back().map_or_else(|| (State::new(net), [0; 32]), |s| (s.state.clone(), s.tape));
        let b = Block::parse(&hex::decode(&raw)?)?;
        let height = b.h.height;
        let next = state.verify(&b, &mut self.verifier)?;
        let tape = qoin_primitives::tape_b::record(&b.wave_seed(), &tape).1;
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
        let json = format!(
            "{{\"height\":{height},\"id\":\"{}\",\"time\":{},\"miner\":\"{}\",\"payout\":\"{}\",\"shares\":[{}],\"split\":[{}],\"tape\":\"{}\",\"seed\":\"{}\"}}",
            hex::encode(b.h.block_id()),
            b.h.timestamp,
            hex::encode(b.miner),
            display(b.payout),
            shares.join(","),
            split.join(","),
            hex::encode(tape),
            hex::encode(b.wave_seed()),
        );
        self.steps.push_back(Step { raw, json, state: next, tape });
        if self.steps.len() > SHOWN {
            self.steps.pop_front();
        }
        Ok(())
    }
}

pub fn serve(listen: &str, node: &str) -> Result<(), Box<dyn std::error::Error>> {
    let server = TcpListener::bind(listen)?;
    println!("Frost.it explorer on http://{} reading {node}", server.local_addr()?);
    let page: Shared = Arc::new(Mutex::new(Err("checking the chain".into())));
    {
        let (page, node) = (page.clone(), node.to_owned());
        thread::spawn(move || {
            let mut chain = Replay::default();
            loop {
                let latest = chain.update(&node, &page).map_err(|e| e.to_string());
                *page.lock().unwrap() = latest;
                thread::sleep(Duration::from_secs(15));
            }
        });
    }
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
            "/healthz" => ("200 OK", "text/plain", "ok".to_owned()),
            "/api/chain" => match &*page.lock().unwrap() {
                Ok(j) => ("200 OK", "application/json", j.clone()),
                Err(e) => ("503 Service Unavailable", "application/json", format!("{{\"error\":\"{}\"}}", esc(e))),
            },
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
