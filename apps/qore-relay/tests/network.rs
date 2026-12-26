//! Several nodes and phones over real sockets on this machine.
use qore_relay::{
    levin::{self, Frame},
    message::Message,
    node::*,
    pool::{Added, Pool, MAX_BYTES},
};
use std::{
    fs,
    io::Read,
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("qore-relay-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    d
}
fn start(d: &PathBuf, peers: &[SocketAddr]) -> (Node, SocketAddr) {
    let node = Node::new(Pool::open(d, MAX_BYTES, now()).unwrap());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap();
    peers.iter().for_each(|p| node.follow(p.to_string()));
    let n = node.clone();
    thread::spawn(move || n.serve(l));
    (node, at)
}
fn message(text: &str) -> Message {
    let mut m = Message { expires: (now() + 3600) as u32, one_time: [5; 32], tag: 7, nonce: 0, payload: text.as_bytes().to_vec() };
    m.mine(now());
    m
}
fn wait(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(15), "{what}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_message_crosses_a_chain_of_nodes_and_reaches_a_waiting_phone() {
    let (d1, d2, d3) = (dir("a"), dir("b"), dir("c"));
    let (a, at_a) = start(&d1, &[]);
    // Already in A before B exists, so B must catch up on it.
    let early = message("early");
    assert_eq!(Client::connect(at_a).unwrap().send(&early).unwrap(), STATUS_OK);
    let (b, at_b) = start(&d2, &[at_a]);
    let (c, at_c) = start(&d3, &[at_b]);
    wait("catch up", || b.held() == 1 && c.held() == 1);

    let mut phone = Client::connect(at_c).unwrap();
    phone.ask(levin::SUBSCRIBE, vec![]).unwrap();
    let live = message("live");
    let mut sender = Client::connect(at_a).unwrap();
    assert_eq!(sender.send(&live).unwrap(), STATUS_OK);
    assert_eq!(sender.send(&live).unwrap(), STATUS_OK, "sending again is harmless");
    let h = phone.notice().unwrap();
    assert_eq!((h.id, h.tag), (live.id(), 7));
    assert_eq!(phone.fetch(&[h.id]).unwrap(), vec![live.clone()]);

    // And back the other way, against the direction the links were opened.
    let back = message("back");
    assert_eq!(phone.send(&back).unwrap(), STATUS_OK);
    wait("flood back", || a.held() == 3);
    let (all, more) = phone.scan(0, 2).unwrap();
    assert!(all.len() == 2 && more);
    let (rest, more) = phone.scan(all[1].seq, 100).unwrap();
    assert!(rest.len() == 1 && !more);
}

#[test]
fn a_node_that_was_down_catches_up_in_both_directions() {
    let (d1, d2) = (dir("d"), dir("e"));
    let (a, at_a) = start(&d1, &[]);
    Client::connect(at_a).unwrap().send(&message("on a")).unwrap();
    let mut p = Pool::open(&d2, MAX_BYTES, now()).unwrap();
    assert!(matches!(p.add(&message("on b"), now()).unwrap(), Added::New(_)));
    // More than one offer holds.
    let many: Vec<_> = (0..4).map(|t| thread::spawn(move || (0..70).map(|i| message(&format!("b {t} {i}"))).collect::<Vec<_>>())).collect();
    for m in many.into_iter().flat_map(|t| t.join().unwrap()) {
        assert!(matches!(p.add(&m, now()).unwrap(), Added::New(_)));
    }
    drop(p);
    let (b, _) = start(&d2, &[at_a]);
    wait("both", || a.held() == 282 && b.held() == 282);
}

#[test]
fn the_store_survives_a_restart_expires_and_stops_at_its_limit() {
    let d = dir("f");
    let t = now();
    let m = message("kept");
    let mut p = Pool::open(&d, 10, t).unwrap();
    let Added::New(seq) = p.add(&m, t).unwrap() else { panic!() };
    assert_eq!(p.add(&message("too much"), t).unwrap(), Added::Full);
    let epoch = p.epoch;
    drop(p);
    fs::write(d.join("00000000000000ff.msg"), b"half a mess").unwrap();
    let mut p = Pool::open(&d, 10, t).unwrap();
    assert_eq!((p.epoch, p.len(), p.header(seq).unwrap().id), (epoch, 1, m.id()));
    assert!(p.head() >= seq);
    assert!(p.get(&m.id(), t + 3601).is_none(), "never served once expired");
    p.expire(t + 3601);
    assert!(p.is_empty());
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "only the epoch file is left");
    assert!(matches!(p.add(&message("room now"), t).unwrap(), Added::New(s) if s > seq));
}

#[test]
fn strangers_and_cheats_are_turned_away() {
    let (node, at) = start(&dir("g"), &[]);
    let ended = |frames: &[Frame]| {
        let mut s = TcpStream::connect(at).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        frames.iter().for_each(|f| f.write(&mut s).unwrap());
        let mut all = vec![];
        // Closed, not left hanging.
        match s.read_to_end(&mut all) {
            Ok(_) => true,
            Err(e) => e.kind() == std::io::ErrorKind::ConnectionReset,
        }
    };
    let good = Frame::request(levin::HANDSHAKE, hello(false, 0));
    let mut other = hello(false, 0);
    other[0] ^= 1;
    assert!(ended(&[Frame::request(levin::HANDSHAKE, other)]), "another network");
    assert!(ended(&[Frame::request(levin::SCAN, vec![0; 10])]), "no handshake");
    assert!(ended(&[good.clone(), Frame::request(9999, vec![])]), "unknown command");
    assert!(ended(&[good.clone(), Frame::request(levin::NEW_MESSAGES, vec![255; 9])]), "broken list");
    assert!(ended(&[good, Frame::request(levin::FETCH, vec![0; 33])]), "broken ids");

    let mut c = Client::connect(at).unwrap();
    let mut lazy = message("x");
    lazy.payload = b"y".to_vec();
    assert_eq!(c.send(&lazy).unwrap(), STATUS_LITTLE_WORK);
    lazy.expires = 1;
    assert_eq!(c.send(&lazy).unwrap(), STATUS_EXPIRED);
    assert_eq!(node.held(), 0);
}

#[test]
fn one_address_cannot_take_every_connection() {
    let (_, at) = start(&dir("h"), &[]);
    let held: Vec<_> = (0..32).map(|_| Client::connect(at).unwrap()).collect();
    assert!(Client::connect(at).is_err());
    drop(held);
    wait("slots freed", || Client::connect(at).is_ok());
}

#[test]
fn a_flood_of_messages_from_one_address_is_slowed() {
    let (node, at) = start(&dir("i"), &[]);
    let m = message("again").bytes();
    let mut c = Client::connect(at).unwrap();
    let status = c.ask(levin::NEW_MESSAGES, list(&vec![m.clone(); 3001])).unwrap();
    assert_eq!((status[2999], status[3000]), (STATUS_OK, STATUS_BUSY));
    // A phone that asked for no answer is hung up on instead of being misled.
    let mut s = TcpStream::connect(at).unwrap();
    Frame::request(levin::HANDSHAKE, hello(false, 0)).write(&mut s).unwrap();
    Frame::notify(levin::NEW_MESSAGES, list(&[m])).write(&mut s).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let _ = s.read_to_end(&mut vec![]).map_err(|e| assert_eq!(e.kind(), std::io::ErrorKind::ConnectionReset));
    assert_eq!(node.held(), 1);
}
