use super::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread,
};

const GENESIS: &str = include_str!("../../../scripts/rc-genesis.hex");
const NET: &str = "11111111111111111111111111111111111111111111111111111111111111aa";
const OWNER: &str = "22222222222222222222222222222222222222222222222222222222222222bb";

/// A stand-in node on a loopback port that answers from a table, and records
/// every submit it receives.
struct Fake {
    addr: String,
    answers: Arc<Mutex<HashMap<String, String>>>,
    submits: Arc<Mutex<Vec<String>>>,
}

fn fake(answers: &[(&str, &str)]) -> Fake {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap().to_string();
    let answers = Arc::new(Mutex::new(
        answers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<HashMap<_, _>>(),
    ));
    let submits = Arc::new(Mutex::new(Vec::new()));
    let (a, s) = (answers.clone(), submits.clone());
    thread::spawn(move || {
        for stream in server.incoming().flatten() {
            let Ok(line) = qoin_p2p::read(&stream) else {
                continue;
            };
            let reply = if let Some(b) = line.strip_prefix("submit ") {
                s.lock().unwrap().push(b.to_owned());
                "accepted".to_owned()
            } else {
                a.lock()
                    .unwrap()
                    .get(&line)
                    .cloned()
                    .unwrap_or_else(|| "ERR unknown command".into())
            };
            let _ = qoin_p2p::send(&stream, &reply);
        }
    });
    Fake {
        addr,
        answers,
        submits,
    }
}

fn status_line(network: &str, height: u64, tip: &str, work: u64) -> String {
    format!("{network} {NET} {height} {tip} 0.00000000 {work} {height}")
}

fn cfg(node: &Fake, peers: &[&Fake]) -> Config {
    Config {
        node: node.addr.clone(),
        peers: peers.iter().map(|p| p.addr.clone()).collect(),
        icelynx: None,
        token: "t".repeat(32),
    }
}

fn bearer() -> String {
    format!("Bearer {}", "t".repeat(32))
}

#[test]
fn parses_status() {
    let s = parse_status(&status_line("QDEV", 3, "ab", 9)).unwrap();
    assert_eq!((s.network.as_str(), s.height, s.chainwork), ("QDEV", 3, 9));
    assert!(parse_status("QDEV x").is_err());
    assert!(parse_status(&status_line("NOPE", 3, "ab", 9)).is_err());
    assert!(parse_status(&status_line("QDEV", 3, "ab", 9).replace(" 9 ", " x ")).is_err());
}

#[test]
fn token_is_required_and_checked() {
    let node = fake(&[]);
    let c = cfg(&node, &[]);
    assert_eq!(route(&c, "GET", "/", None).code, "200 OK");
    assert_eq!(route(&c, "GET", "/healthz", None).code, "200 OK");
    for auth in [
        None,
        Some("Bearer wrong"),
        Some("t"),
        Some(&*format!("Bearer {}", "t".repeat(31))),
        Some(&*format!("Bearer {}", "t".repeat(33))),
    ] {
        assert_eq!(
            route(&c, "GET", "/api/overview", auth).code,
            "401 Unauthorized",
            "{auth:?}"
        );
        assert_eq!(
            route(&c, "POST", "/api/sync?peer=x", auth).code,
            "401 Unauthorized"
        );
    }
    assert_eq!(
        route(&c, "GET", "/api/sync", Some(&bearer())).code,
        "405 Method Not Allowed"
    );
    assert_eq!(route(&c, "GET", "/nope", None).code, "404 Not Found");
}

#[test]
fn panel_binds_loopback_only() {
    assert!(bind("0.0.0.0:0").is_err());
    assert!(bind("127.0.0.1:0").is_ok());
}

#[test]
fn overview_compares_peers() {
    let node = fake(&[("status", &status_line("QDEV", 2, "aa", 10))]);
    let ahead = fake(&[("status", &status_line("QDEV", 3, "bb", 20))]);
    let same = fake(&[("status", &status_line("QDEV", 2, "aa", 10))]);
    let gone = "127.0.0.1:1".to_owned();
    let mut c = cfg(&node, &[&ahead, &same]);
    c.peers.push(gone);
    let r = route(&c, "GET", "/api/overview", Some(&bearer()));
    assert_eq!(r.code, "200 OK");
    assert!(r.body.contains("\"relation\":\"ahead\""), "{}", r.body);
    assert!(r.body.contains("\"relation\":\"in sync\""), "{}", r.body);
    assert!(r.body.contains("\"reachable\":false"), "{}", r.body);
    assert!(r.body.contains("\"syncable\":true"));
}

#[test]
fn recent_blocks_and_lookup() {
    let lock = format!("QME1:M:1337:{OWNER}");
    let node = fake(&[
        ("status", &status_line("QDEV", 1, "aa", 1)),
        ("get 0", GENESIS.trim()),
        (&format!("handle {OWNER}"), "frosty"),
        (
            &format!("balance {OWNER}"),
            "available=13.37013370 immature=0.00000000",
        ),
        (&format!("coins {OWNER}"), "UTXO\nabcd 1337013370 60"),
        ("resolve frosty", OWNER),
    ]);
    let c = cfg(&node, &[]);
    let r = route(&c, "GET", "/api/blocks?last=5", Some(&bearer()));
    assert_eq!(r.code, "200 OK", "{}", r.body);
    assert!(r.body.contains("\"height\":0"), "{}", r.body);
    for q in [OWNER.to_owned(), lock, "frosty".into()] {
        let path = format!("/api/lookup?q={}", q.replace(':', "%3A"));
        let r = route(&c, "GET", &path, Some(&bearer()));
        assert_eq!(r.code, "200 OK", "{q}: {}", r.body);
        assert!(r.body.contains("\"name\":\"frosty\""), "{}", r.body);
        assert!(
            r.body.contains("\"available\":\"13.37013370\""),
            "{}",
            r.body
        );
        assert!(
            r.body.contains("\"amount\":\"13.37013370\",\"unlock\":60"),
            "{}",
            r.body
        );
    }
    let r = route(&c, "GET", "/api/lookup?q=%3Cscript%3E", Some(&bearer()));
    assert_eq!(r.code, "502 Bad Gateway");
}

#[test]
fn sync_pulls_heavier_chain_from_configured_peer_only() {
    let node = fake(&[("status", &status_line("QDEV", 0, NET, 0))]);
    let peer = fake(&[
        ("status", &status_line("QDEV", 1, "bb", 5)),
        ("get 0", GENESIS.trim()),
    ]);
    let c = cfg(&node, &[&peer]);
    let r = route(&c, "POST", "/api/sync?peer=127.0.0.1:9", Some(&bearer()));
    assert_eq!(r.code, "400 Bad Request");
    assert!(node.submits.lock().unwrap().is_empty());
    let r = route(
        &c,
        "POST",
        &format!("/api/sync?peer={}", peer.addr),
        Some(&bearer()),
    );
    assert_eq!(r.code, "200 OK", "{}", r.body);
    assert_eq!(
        node.submits.lock().unwrap().as_slice(),
        [GENESIS.trim().to_owned()]
    );

    // Nothing to pull from a lighter peer.
    node.answers
        .lock()
        .unwrap()
        .insert("status".into(), status_line("QDEV", 1, "bb", 5));
    assert!(sync(&node.addr, &peer.addr)
        .unwrap()
        .starts_with("nothing to do"));
}

#[test]
fn loopback_only_networks_never_sync() {
    for net in ["QTST", "QOIN-RC"] {
        let node = fake(&[("status", &status_line(net, 0, NET, 0))]);
        let peer = fake(&[
            ("status", &status_line(net, 1, "bb", 5)),
            ("get 0", GENESIS.trim()),
        ]);
        assert!(sync(&node.addr, &peer.addr)
            .unwrap_err()
            .contains("loopback only"));
        assert!(node.submits.lock().unwrap().is_empty());
    }
}

#[test]
fn sync_refuses_other_network() {
    let node = fake(&[("status", &status_line("QDEV", 0, NET, 0))]);
    let other = status_line("QDEV", 1, "bb", 5).replace(NET, &"3".repeat(64));
    let peer = fake(&[("status", &other)]);
    assert!(sync(&node.addr, &peer.addr)
        .unwrap_err()
        .contains("different network"));
}

#[test]
fn json_and_query_escaping() {
    assert_eq!(js("a\"b\\c\n"), "\"a\\\"b\\\\c\\u000a\"");
    assert_eq!(
        query("a=1&peer=127.0.0.1%3A8&x", "peer").as_deref(),
        Some("127.0.0.1:8")
    );
    assert_eq!(unescape("%zz%4"), "%zz%4");
    assert_eq!(unescape("%E2%9D%84+x"), "❄ x");
}
