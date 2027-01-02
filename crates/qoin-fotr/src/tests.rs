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

#[test]
fn shared_profile_and_strict_standalone_frame_vectors() {
    use std::io::Cursor;
    let cases = include_str!("../../../test-vectors/fotr-wire-v2.tsv");
    let mut tested = 0;
    for row in cases.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let cols: Vec<_> = row.split('\t').collect();
        assert_eq!(cols.len(), 6);
        let data = if cols[5] == "-" { vec![] } else { hex::decode(cols[5]).unwrap() };
        assert_eq!(identify_wire_profile(&data).id(), cols[1], "{}", cols[0]);
        let mut cursor = Cursor::new(&data);
        // frame_read is streaming; a standalone fixture is exactly one frame,
        // so additional bytes intentionally do not pass this vector.
        let result = frame_read(&mut cursor);
        let exact = result.is_ok() && cursor.position() as usize == data.len();
        assert_eq!(exact, cols[2] == "ok", "{}", cols[0]);
        tested += 1;
    }
    assert_eq!(tested, 33);
}

#[test]
fn sender_enforces_frame_limit_before_writing() {
    let mut bytes = Vec::new();
    assert!(frame_write(&mut bytes, &[]).is_err());
    assert!(bytes.is_empty());
    assert!(frame_write(&mut bytes, &vec![0; MAX_FRAME + 1]).is_err());
    assert!(bytes.is_empty());
    frame_write(&mut bytes, &[7]).unwrap();
    assert_eq!(frame_read(&bytes[..]).unwrap(), vec![7]);
}

#[test]
fn max_plaintext_with_full_ratchet_and_reveal_overhead_fits() {
    let (mut c, mut s, _, _, _) = pair(false);
    let f = c.seal(b"first").unwrap();
    s.open(&f).unwrap();
    let r = s.seal(b"reply").unwrap();
    c.open(&r).unwrap();
    // Public revealed MAC fields are ignored by the opener; pad the queue
    // with dummy test-only values to exercise the maximum wire overhead.
    c.reveal.resize_with(255, || Zeroizing::new([0; 32]));
    let before = c.sent;
    assert!(c.seal(&vec![1u8; MAX_PLAIN + 1]).is_err());
    assert_eq!(c.sent, before);
    let body = vec![2u8; MAX_PLAIN];
    let f = c.seal(&body).unwrap();
    assert!(f.len() <= MAX_FRAME);
    let mut bytes = Vec::new();
    frame_write(&mut bytes, &f).unwrap();
    let decoded = frame_read(&bytes[..]).unwrap();
    assert_eq!(s.open(&decoded).unwrap(), body);
}
