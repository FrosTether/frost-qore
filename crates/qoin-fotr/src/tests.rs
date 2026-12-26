use super::*;
use std::os::unix::net::UnixStream;
use std::thread;

fn pair(client_id: bool) -> (Session, Session, UnixStream, UnixStream, Option<PublicId>) {
    let server = Identity::generate().unwrap();
    let pin = server.public().fingerprint();
    let me = client_id.then(|| Identity::generate().unwrap());
    let me_pub = me.as_ref().map(|i| i.public());
    let (a, b) = UnixStream::pair().unwrap();
    let t = thread::spawn(move || accept(b, &server).unwrap());
    let (a, c) = connect(a, &pin, me.as_ref()).unwrap();
    let (b, s) = t.join().unwrap();
    (c, s, a, b, me_pub)
}

#[test]
fn anonymous_rpc_round_trip() {
    let (mut c, mut s, mut a, mut b, _) = pair(false);
    assert!(s.peer.is_none());
    c.send(&mut a, b"status").unwrap();
    assert_eq!(s.recv(&mut b).unwrap(), b"status");
    s.send(&mut b, b"OM-REHEARSAL ab 7").unwrap();
    assert_eq!(c.recv(&mut a).unwrap(), b"OM-REHEARSAL ab 7");
}

#[test]
fn mutual_identity_is_hidden_and_proven() {
    let (mut c, mut s, _, _, me) = pair(true);
    assert!(s.peer == me && s.peer.is_some());
    let f = c.seal(b"hi").unwrap();
    assert_eq!(s.open(&f).unwrap(), b"hi");
}

#[test]
fn ratchets_heal_and_keys_move_on() {
    let (mut c, mut s, _, _, _) = pair(true);
    let mut last_root = c.send_root.clone();
    for round in 0..6 {
        for i in 0..3 {
            let msg = format!("c{round}.{i}");
            let f = c.seal(msg.as_bytes()).unwrap();
            assert_eq!(f[4 + 4] == 1, round > 0 && i == 0, "client ratchets once per turn");
            assert_eq!(s.open(&f).unwrap(), msg.as_bytes());
        }
        let f = s.seal(b"ack").unwrap();
        assert_eq!(c.open(&f).unwrap(), b"ack");
        if round > 0 {
            assert!(!eq(&c.send_root[..], &last_root[..]), "a fresh KEM secret entered the root");
        }
        last_root = c.send_root.clone();
    }
}

#[test]
fn crossed_messages_still_open() {
    let (mut c, mut s, _, _, _) = pair(false);
    let f = c.seal(b"1").unwrap();
    s.open(&f).unwrap();
    let g = s.seal(b"2").unwrap();
    c.open(&g).unwrap();
    // Both speak at once: each ratchets against the other's previous key.
    let f = c.seal(b"3").unwrap();
    let g2 = s.seal(b"4").unwrap();
    assert_eq!(s.open(&f).unwrap(), b"3");
    assert_eq!(c.open(&g2).unwrap(), b"4");
    let f = c.seal(b"5").unwrap();
    assert_eq!(s.open(&f).unwrap(), b"5");
}

#[test]
fn tampering_replay_and_wrong_pin_fail() {
    let (mut c, mut s, _, _, _) = pair(false);
    let f = c.seal(b"pay 5").unwrap();
    for i in [0, 6, 20, f.len() - 40, f.len() - 1] {
        let mut bad = f.clone();
        bad[i] ^= 1;
        assert!(s.open(&bad).is_err());
    }
    assert_eq!(s.open(&f).unwrap(), b"pay 5");
    assert!(s.open(&f).is_err(), "replay");
    let server = Identity::generate().unwrap();
    let (a, b) = UnixStream::pair().unwrap();
    let t = thread::spawn(move || accept(b, &server));
    assert!(connect(a, &"00".repeat(16), None).is_err());
    let _ = t.join();
}

#[test]
fn lengths_are_padded_and_mac_keys_are_revealed() {
    let (mut c, mut s, _, _, _) = pair(false);
    let short = c.seal(b"a").unwrap();
    s.open(&short).unwrap();
    let r = s.seal(b"b").unwrap();
    c.open(&r).unwrap();
    let long = c.seal(&[7u8; 200]).unwrap();
    // Same 256-byte bucket: the 1-byte and 200-byte bodies look alike.
    let body = |f: &[u8]| f.len() - 4 - u32::from_be_bytes(f[..4].try_into().unwrap()) as usize - 32;
    assert_eq!(body(&short), body(&long));
    // The client's second message reveals the MAC key of the reply it checked,
    // so anyone holding the transcript could have forged that reply.
    let hl = u32::from_be_bytes(long[..4].try_into().unwrap()) as usize;
    let head = &long[4..4 + hl];
    assert_eq!(head[head.len() - 33], 1);
    let revealed = &head[head.len() - 32..];
    let rh = u32::from_be_bytes(r[..4].try_into().unwrap()) as usize;
    let (rhead, rest) = r[4..].split_at(rh);
    let (rbody, rtag) = rest.split_at(rest.len() - 32);
    assert!(eq(&kdf("tag", &[revealed, rhead, rbody])[..], rtag));
}

#[test]
fn identity_round_trips() {
    let id = Identity::generate().unwrap();
    let back = Identity::from_bytes(&id.to_bytes()).unwrap();
    assert!(back.public() == id.public());
    assert_eq!(id.public().fingerprint().len(), 32);
}
