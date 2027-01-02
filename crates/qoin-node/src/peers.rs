//! Sealed peer port. Every connection runs the fOTR v2 handshake (ML-KEM-1024
//! and X25519) before a command is read. A node may name the peer keys it
//! accepts; QTST and the QOIN candidate must. Peers get the same read and relay
//! commands as the public port, nothing more.
use super::{ask, Job, R};
use qoin_p2p::{accept, setup, Identity};
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::Write,
    net::{IpAddr, TcpListener, TcpStream},
    path::Path,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Instant,
};

const CONNECTIONS: usize = 16;
const PER_ADDRESS: usize = 4;
/// New connections from one address: a burst, then one every second.
const CONNECTS: (f64, f64) = (20.0, 1.0);
/// Requests on one connection: a burst, then this many a second.
const REQUESTS: (f64, f64) = (400.0, 100.0);
/// Addresses remembered for the connection limit.
const REMEMBER: usize = 4096;

pub struct Bucket {
    left: f64,
    at: Instant,
}
impl Bucket {
    fn new(limit: (f64, f64), at: Instant) -> Self {
        Self { left: limit.0, at }
    }
    fn take(&mut self, (burst, rate): (f64, f64), now: Instant) -> bool {
        self.left = (self.left + now.duration_since(self.at).as_secs_f64() * rate).min(burst);
        self.at = now;
        let ok = self.left >= 1.0;
        if ok {
            self.left -= 1.0;
        }
        ok
    }
}
#[derive(Default)]
struct Door {
    open: HashMap<IpAddr, usize>,
    recent: HashMap<IpAddr, Bucket>,
}
impl Door {
    fn enter(&mut self, ip: IpAddr, now: Instant) -> bool {
        if self.recent.len() >= REMEMBER && !self.recent.contains_key(&ip) {
            self.recent.retain(|_, b| now.duration_since(b.at).as_secs_f64() * CONNECTS.1 < CONNECTS.0);
            if self.recent.len() >= REMEMBER {
                return false;
            }
        }
        let paced = self.recent.entry(ip).or_insert_with(|| Bucket::new(CONNECTS, now)).take(CONNECTS, now);
        let here = self.open.get(&ip).copied().unwrap_or(0);
        if !paced || here >= PER_ADDRESS || self.open.values().sum::<usize>() >= CONNECTIONS {
            return false;
        }
        self.open.insert(ip, here + 1);
        true
    }
    fn leave(&mut self, ip: IpAddr) {
        if let Some(n) = self.open.get_mut(&ip) {
            *n -= 1;
            if *n == 0 {
                self.open.remove(&ip);
            }
        }
    }
}

/// This node's long-term key, made on first use and readable only by its owner.
pub fn identity(path: &Path) -> R<Identity> {
    if path.try_exists()? {
        #[cfg(unix)]
        if std::os::unix::fs::PermissionsExt::mode(&fs::metadata(path)?.permissions()) & 0o077 != 0 {
            return Err("the node key file must be readable only by its owner (chmod 600)".into());
        }
        return Ok(Identity::from_bytes(&fs::read(path)?)?);
    }
    let id = Identity::generate()?;
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(&id.to_bytes())?;
    file.sync_all()?;
    Ok(id)
}

/// Comma-separated fingerprints, 32 lowercase hex characters each.
pub fn keys(list: &str) -> R<BTreeSet<String>> {
    list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        if s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            Ok(s.to_owned())
        } else {
            Err("a peer key is 32 lowercase hex characters".into())
        }
    }).collect()
}

fn talk(stream: TcpStream, id: &Identity, allowed: &BTreeSet<String>, jobs: &mpsc::Sender<Job>) -> Result<(), String> {
    setup(&stream).map_err(|e| e.to_string())?;
    let (mut stream, mut session) = accept(stream, id).map_err(str::to_owned)?;
    let mut pace = Bucket::new(REQUESTS, Instant::now());
    loop {
        // The first record that opens also proves the client holds the key it named.
        let Ok(line) = session.recv(&mut stream) else { return Ok(()) };
        if !allowed.is_empty() && !session.peer.as_ref().is_some_and(|p| allowed.contains(&p.fingerprint())) {
            let _ = session.send(&mut stream, b"ERR this node does not know your key");
            return Err("unknown peer key".into());
        }
        if !pace.take(REQUESTS, Instant::now()) {
            let _ = session.send(&mut stream, b"ERR too many requests");
            return Err("peer over its request limit".into());
        }
        let line = String::from_utf8(line).map_err(|_| "request is not text")?;
        let reply = ask(jobs, line, true).unwrap_or_else(|| "ERR node busy".into());
        session.send(&mut stream, reply.as_bytes()).map_err(str::to_owned)?;
    }
}

pub fn serve(listener: TcpListener, id: Arc<Identity>, allowed: BTreeSet<String>, jobs: mpsc::Sender<Job>) {
    let (door, allowed) = (Arc::new(Mutex::new(Door::default())), Arc::new(allowed));
    for stream in listener.incoming().flatten() {
        let Ok(ip) = stream.peer_addr().map(|a| a.ip()) else { continue };
        if !door.lock().unwrap().enter(ip, Instant::now()) {
            continue;
        }
        let (door, id, allowed, jobs) = (door.clone(), id.clone(), allowed.clone(), jobs.clone());
        thread::spawn(move || {
            if let Err(e) = talk(stream, &id, &allowed, &jobs) {
                println!("sealed peer {ip}: {e}");
            }
            door.lock().unwrap().leave(ip);
        });
    }
}

#[test]
fn limits_hold_and_recover() {
    use std::time::Duration;
    let (mut door, t) = (Door::default(), Instant::now());
    let ip = |n: u8| IpAddr::from([10, 0, 0, n]);
    for _ in 0..PER_ADDRESS {
        assert!(door.enter(ip(1), t));
    }
    assert!(!door.enter(ip(1), t));
    for n in 2..=4 {
        for _ in 0..PER_ADDRESS {
            assert!(door.enter(ip(n), t));
        }
    }
    // Full for everyone, until someone leaves.
    assert!(!door.enter(ip(9), t));
    door.leave(ip(2));
    assert!(door.enter(ip(9), t));
    // One address cannot keep dialling, and is welcome again after a pause.
    let mut door = Door::default();
    let dialled = (0..100).filter(|_| door.enter(ip(1), t) && { door.leave(ip(1)); true }).count();
    assert_eq!(dialled, CONNECTS.0 as usize);
    assert!(door.enter(ip(1), t + Duration::from_secs(2)));
}
#[test]
fn peer_keys_are_spelled_one_way() {
    assert_eq!(keys(" , ").unwrap().len(), 0);
    assert_eq!(keys(&format!("{0},{0}", "ab".repeat(16))).unwrap().len(), 1);
    for bad in ["ab", &"AB".repeat(16), &"zz".repeat(16)] {
        assert!(keys(bad).is_err());
    }
}
