//! Restricted FOT2 gateway for the zero-value OM-REHEARSAL follower.
//! This opt-in path is loopback-only and accepts one read-only command from
//! an explicitly pinned client. Legacy gateway behavior is not used here.
use qoin_fotr::{accept, Identity};
use qoin_p2p::rehearsal::{self, MAX_REHEARSAL_PEERS};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
};

fn one_request<S: Read + Write>(
    stream: S,
    id: &Identity,
    allowed: &[String],
    upstream: impl Fn(&str) -> Result<String, String>,
) -> Result<(), String> {
    let (mut stream, mut session) = accept(stream, id).map_err(str::to_owned)?;
    // accept() has read the claimed identity, but the first authenticated
    // encrypted frame is the proof that the client knows its private key.
    // Never access the upstream before that frame successfully opens.
    let raw = session.recv(&mut stream).map_err(str::to_owned)?;
    let reply = (|| -> Result<String, String> {
        let peer = session
            .peer
            .as_ref()
            .ok_or("anonymous rehearsal peer")?
            .fingerprint();
        if !allowed.contains(&peer) {
            return Err("rehearsal peer not allowlisted".into());
        }
        let command = std::str::from_utf8(&raw).map_err(|_| "nontext rehearsal request")?;
        if !rehearsal::read_command(command) {
            return Err("not a rehearsal read command".into());
        }
        let status = upstream("status")?;
        if !rehearsal::valid_status(&status) {
            return Err("different rehearsal upstream network".into());
        }
        if command == "status" {
            Ok(status)
        } else {
            upstream(command)
        }
    })()
    .unwrap_or_else(|e| format!("ERR {e}"));
    session
        .send(&mut stream, reply.as_bytes())
        .map_err(str::to_owned)
}

pub fn run(path: &Path, listen: &str, port: u16, pins: &str) -> Result<(), String> {
    let addr: SocketAddr = listen
        .parse()
        .map_err(|_| "listen address must be a loopback literal")?;
    if !addr.ip().is_loopback() || port == 0 {
        return Err(
            "rehearsal gateway is loopback-only and requires a nonzero upstream port".into(),
        );
    }
    let id = Arc::new(rehearsal::load_identity(path)?);
    let allowed = Arc::new(rehearsal::allowlist(pins)?);
    if allowed.contains(&id.public().fingerprint()) {
        return Err("rehearsal peers must have different identities".into());
    }
    let status = qoin_p2p::rpc(port, "status")?;
    if !rehearsal::valid_status(&status) {
        return Err("different rehearsal upstream network".into());
    }
    let listener = TcpListener::bind(addr).map_err(|e| e.to_string())?;
    println!(
        "rehearsal read-only gateway on {} pin={}",
        listener.local_addr().map_err(|e| e.to_string())?,
        id.public().fingerprint()
    );
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming().flatten() {
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_REHEARSAL_PEERS {
            open.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let (open, id, allowed) = (open.clone(), id.clone(), allowed.clone());
        thread::spawn(move || {
            if qoin_p2p::setup(&stream).is_ok() {
                // Never log decrypted commands or peer identity bytes.
                let _ = one_request(stream, &id, &allowed, |cmd| qoin_p2p::rpc(port, cmd));
            }
            open.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    fn status() -> String {
        // The rehearsal ID is public and fixed by qoin-primitives; use the
        // actual application's status shape. This is not a ledger fixture.
        "OM-REHEARSAL 51f0fe8daeb58d7b664a95bb287f79a7e9476bb2d11a80ac19f491773a4809ed 0 51f0fe8daeb58d7b664a95bb287f79a7e9476bb2d11a80ac19f491773a4809ed 0.00000000 0 0".to_string()
    }

    fn pair() -> (UnixStream, UnixStream) {
        let (a, b) = UnixStream::pair().unwrap();
        for s in [&a, &b] {
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        }
        (a, b)
    }

    fn request(
        client: Option<&Identity>,
        allow_client: &Identity,
        command: &str,
        correct_network: bool,
        correct_pin: bool,
    ) -> (Result<String, String>, usize) {
        let server = Identity::generate().unwrap();
        let pin = if correct_pin {
            server.public().fingerprint()
        } else {
            "0".repeat(32)
        };
        let allowed = vec![allow_client.public().fingerprint()];
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let (a, b) = pair();
        let t = thread::spawn(move || {
            one_request(b, &server, &allowed, |cmd| {
                seen.fetch_add(1, Ordering::SeqCst);
                Ok(match cmd {
                    "status" if correct_network => status(),
                    "status" => "QOIN-RC wrong network".into(),
                    "get 0" => "block-bytes".into(),
                    "pool" => "POOL".into(),
                    _ => panic!("forbidden request reached upstream"),
                })
            })
        });
        let out = (|| -> Result<String, String> {
            let (mut a, mut s) = qoin_fotr::connect(a, &pin, client).map_err(str::to_owned)?;
            s.send(&mut a, command.as_bytes()).map_err(str::to_owned)?;
            String::from_utf8(s.recv(&mut a).map_err(str::to_owned)?).map_err(|e| e.to_string())
        })();
        let _ = t.join().unwrap();
        (out, calls.load(Ordering::SeqCst))
    }

    #[test]
    fn only_allowed_proven_client_and_read_command_reach_upstream() {
        let allowed = Identity::generate().unwrap();
        let wrong = Identity::generate().unwrap();
        let (reply, calls) = request(Some(&allowed), &allowed, "get 0", true, true);
        assert_eq!((reply.unwrap(), calls), ("block-bytes".into(), 2));
        for (client, command) in [
            (None, "status"),
            (Some(&wrong), "status"),
            (Some(&allowed), "submit abc"),
            (Some(&allowed), "template abc -"),
            (Some(&allowed), "get 0\nstatus"),
        ] {
            let (reply, calls) = request(client, &allowed, command, true, true);
            assert!(reply.unwrap().starts_with("ERR "));
            assert_eq!(calls, 0);
        }
        let (reply, calls) = request(Some(&allowed), &allowed, "get 0", false, true);
        assert!(reply.unwrap().contains("different rehearsal upstream"));
        assert_eq!(calls, 1); // status only; the get never reached it.
        let (reply, calls) = request(Some(&allowed), &allowed, "status", true, false);
        assert!(reply.is_err());
        assert_eq!(calls, 0);
    }

    #[test]
    fn old_authenticated_frame_does_not_replay_on_a_fresh_session() {
        let server = Arc::new(Identity::generate().unwrap());
        let client = Identity::generate().unwrap();
        let pin = server.public().fingerprint();
        let allowed = vec![client.public().fingerprint()];
        let (a, b) = pair();
        let (sid, peers) = (server.clone(), allowed.clone());
        let first = thread::spawn(move || one_request(b, &sid, &peers, |_| Ok(status())));
        let (mut a, mut c) = qoin_fotr::connect(a, &pin, Some(&client)).unwrap();
        let old = c.seal(b"status").unwrap();
        a.write_all(b"FOT2").unwrap();
        a.write_all(&(old.len() as u32).to_be_bytes()).unwrap();
        a.write_all(&old).unwrap();
        assert_eq!(c.recv(&mut a).unwrap(), status().as_bytes());
        first.join().unwrap().unwrap();
        // Same client identity, new handshake and fresh transcript; old
        // encrypted request cannot authenticate, even though the pin is allowed.
        let (a, b) = pair();
        let second = thread::spawn(move || {
            one_request(b, &server, &allowed, |_| panic!("replay reached upstream"))
        });
        let (mut a, _fresh) = qoin_fotr::connect(a, &pin, Some(&client)).unwrap();
        a.write_all(b"FOT2").unwrap();
        a.write_all(&(old.len() as u32).to_be_bytes()).unwrap();
        a.write_all(&old).unwrap();
        assert!(second.join().unwrap().is_err());
    }
}
