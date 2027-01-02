//! Interop peer for the FrozenOpus Java tests. Echoes with "re:" in front.
//!   fot2-peer 768|1024 serve PORT COUNT      prints the fingerprint, then serves COUNT sessions
//!   fot2-peer 768|1024 dial PORT FINGERPRINT runs one session of 12 turns
macro_rules! peer {
    ($suite:ident, $args:expr) => {{
        use qoin_fotr::$suite::{accept, connect, Identity};
        let a = $args;
        let port: u16 = a[3].parse().unwrap();
        if a[2] == "serve" {
            let id = Identity::generate().unwrap();
            let l = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
            println!("{}", id.public().fingerprint());
            for _ in 0..a[4].parse::<u32>().unwrap() {
                let (mut s, mut session) = accept(l.accept().unwrap().0, &id).unwrap();
                let mut turns = 0;
                while let Ok(m) = session.recv(&mut s) {
                    session.send(&mut s, &[b"re:", &m[..]].concat()).unwrap();
                    turns += 1;
                }
                println!("session turns={turns} named={}", session.peer.is_some());
            }
        } else {
            let me = Identity::generate().unwrap();
            let s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            let (mut s, mut session) = connect(s, &a[4], Some(&me)).unwrap();
            for n in 0..12usize {
                let m = vec![n as u8; n * 97];
                session.send(&mut s, &m).unwrap();
                assert_eq!(session.recv(&mut s).unwrap(), [b"re:", &m[..]].concat());
            }
            println!("dialled turns=12 me={}", me.public().fingerprint());
        }
    }};
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a[1].as_str() {
        "768" => peer!(mlkem768, &a),
        "1024" => peer!(mlkem1024, &a),
        _ => panic!("768 or 1024"),
    }
}
