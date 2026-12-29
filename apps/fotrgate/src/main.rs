//! fotrgate IDENTITY_FILE LISTEN_ADDR UPSTREAM_PORT
//!
//! Takes fOTR v2 connections on LISTEN_ADDR (for example 0.0.0.0:47120), opens
//! each request, passes it as plain QDEV to UPSTREAM_PORT on 127.0.0.1 (a node
//! or the FrostHum listen gateway), and seals the reply. The identity file is
//! made on first run (mode 0600); its fingerprint goes in client addresses:
//! fotr://HOST:PORT#FINGERPRINT. Every connection has fresh keys.
mod rehearsal_gate;
use qoin_fotr::{accept, Identity};
use std::{fs, io::Write, net::{TcpListener, TcpStream}, os::unix::fs::OpenOptionsExt, path::Path, thread, time::Duration};

fn identity(path: &Path) -> Result<Identity, String> {
    if path.exists() {
        return Identity::from_bytes(&fs::read(path).map_err(|e| e.to_string())?).map_err(str::to_owned);
    }
    let id = Identity::generate().map_err(str::to_owned)?;
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|e| e.to_string())?;
    f.write_all(&id.to_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    Ok(id)
}

fn serve(s: TcpStream, id: &Identity, upstream: u16) -> Result<(), String> {
    s.set_read_timeout(Some(Duration::from_secs(20))).map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    let (mut s, mut session) = accept(s, id).map_err(str::to_owned)?;
    let cmd = String::from_utf8(session.recv(&mut s).map_err(str::to_owned)?).map_err(|_| "not text")?;
    let reply = match qoin_p2p::rpc(upstream, &cmd) {
        Ok(r) => r,
        Err(e) => format!("ERR {e}"),
    };
    session.send(&mut s, reply.as_bytes()).map_err(str::to_owned)
}

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    if a.len() == 3 && a[1] == "--init-rehearsal-identity" {
        let id = qoin_p2p::rehearsal::create_identity(Path::new(&a[2]))?;
        println!("rehearsal peer fingerprint={}", id.public().fingerprint());
        return Ok(());
    }
    if a.len() == 6 && a[1] == "--rehearsal" {
        return rehearsal_gate::run(Path::new(&a[2]), &a[3], a[4].parse().map_err(|_| "upstream port")?, &a[5]);
    }
    if a.len() != 4 {
        return Err("fotrgate IDENTITY_FILE LISTEN_ADDR UPSTREAM_PORT | --init-rehearsal-identity FILE | --rehearsal IDENTITY_FILE LOOPBACK_ADDR UPSTREAM_PORT ALLOWLIST".into());
    }
    let id: &'static Identity = Box::leak(Box::new(identity(Path::new(&a[1]))?));
    let upstream: u16 = a[3].parse().map_err(|_| "upstream port")?;
    let listener = TcpListener::bind(&a[2]).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    println!("fOTR v2 gateway on {} -> 127.0.0.1:{upstream}", a[2]);
    println!("clients use fotr://YOUR_HOST:{port}#{}", id.public().fingerprint());
    let live = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for s in listener.incoming().flatten() {
        if live.load(std::sync::atomic::Ordering::Relaxed) >= 64 {
            continue; // ML-KEM work per connection: cap concurrent handshakes
        }
        let live = live.clone();
        live.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        thread::spawn(move || {
            if let Err(e) = serve(s, id, upstream) {
                eprintln!("fotr: {e}");
            }
            live.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        });
    }
    Ok(())
}
