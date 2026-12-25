//! One CPU worker. A finite job ends after COUNT blocks or on cancellation.
mod phase;
use qoin_consensus::{parse_hash, Block};
use qoin_p2p::rpc;
use qoin_pow::Worker;
use std::{
    env,
    thread::sleep,
    time::{Duration, Instant},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if !(4..=5).contains(&args.len()) {
        return Err("frostweaver [HOST:]PORT LOCK COUNT|--share [HZ]|--verify [PAYMENT_FILE]   (QOIN_TONE=HZ names the winner's solfeggio on OM-REHEARSAL)".into());
    }
    let port = args[1].as_str();
    if args[3] == "--share" {
        let owner = parse_hash(&args[2])?;
        let status = rpc(port, "status")?;
        let net = parse_hash(status.split_whitespace().nth(1).ok_or("network")?)?;
        if !qoin_consensus::shared_network(net) {
            return Err("node is not on a shared-reward network".into());
        }
        let job = rpc(port, "share-job")?;
        let fields: Vec<_> = job.split_whitespace().collect();
        let [parent, height, bits] = fields.as_slice() else { return Err("invalid share job".into()); };
        let mut nonce = [0u8;8];
        std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut nonce)?;
        let tone_hz = args.get(4).cloned();
        let tone = match &tone_hz {
            Some(hz) => qoin_consensus::SOLFEGGIO.iter().position(|&t| t.to_string() == *hz).ok_or("pick one of the nine solfeggio tones in Hz")? as u8,
            None => qoin_consensus::NO_TONE,
        };
        let mut share = qoin_consensus::Share { owner, nonce: u64::from_le_bytes(nonce), tone };
        let mut worker = Worker::default();
        let (tip, index, target) = (parse_hash(parent)?, height.parse()?, bits.parse()?);
        let mut poll = Instant::now();
        while !share.valid_on(net, tip, index, target, &mut worker)? {
            share.nonce = share.nonce.checked_add(1).ok_or("nonce exhausted")?;
            if poll.elapsed() >= Duration::from_secs(2) {
                if rpc(port, "share-job")? != job {return Err("stale share job".into());}
                poll = Instant::now();
            }
        }
        let tail = tone_hz.map_or(String::new(), |hz| format!(" {hz}"));
        println!("{}", rpc(port, &format!("share {parent} {} {}{tail}",args[2],share.nonce))?);
        return Ok(());
    }
    if args[3] == "--verify" && args.len() == 4 {
        // Rebuild the parent block's five-minute sine here, then find a
        // verifier proof bound to it. Verifiers split each block's 20%.
        let owner = parse_hash(&args[2])?;
        let job = rpc(port, "verify-job")?;
        let fields: Vec<_> = job.split_whitespace().collect();
        let [parent, height, bits, node_sine] = fields.as_slice() else { return Err("invalid verify job".into()); };
        let index: u64 = height.parse()?;
        if index == 0 { return Err("nothing to verify before the first block".into()); }
        let prev = Block::parse(&hex::decode(rpc(port, &format!("get {}", index - 1))?)?)?;
        if hex::encode(prev.h.block_id()) != *parent { return Err("stale verify job".into()); }
        let started = Instant::now();
        let sine = qoin_consensus::sine_digest(&prev.wave_seed());
        if hex::encode(sine) != *node_sine { return Err("this node's sine does not match the one rebuilt here".into()); }
        println!("Rebuilt the sine of block {} in {:.1}s: {}", index - 1, started.elapsed().as_secs_f32(), hex::encode(sine));
        let net = parse_hash(rpc(port, "status")?.split_whitespace().nth(1).ok_or("network")?)?;
        let mut nonce = [0u8; 8];
        std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut nonce)?;
        let mut v = qoin_consensus::Verify { owner, nonce: u64::from_le_bytes(nonce) };
        let mut worker = Worker::default();
        let (tip, target) = (parse_hash(parent)?, bits.parse()?);
        let mut poll = Instant::now();
        while !v.valid_on(net, tip, sine, index, target, &mut worker)? {
            v.nonce = v.nonce.wrapping_add(1);
            if poll.elapsed() >= Duration::from_secs(2) {
                if rpc(port, "verify-job")? != job { return Err("stale verify job".into()); }
                poll = Instant::now();
            }
        }
        println!("{}", rpc(port, &format!("verify {parent} {} {}", args[2], v.nonce))?);
        return Ok(());
    }
    let count = args[3].parse::<u64>()?;
    if !(1..=512).contains(&count) {
        return Err("count 1..512".into());
    }
    let status = rpc(port, "status")?;
    let net = parse_hash(status.split_whitespace().nth(1).ok_or("network")?)?;
    let miner = parse_hash(&args[2])?;
    let mut w = Worker::default();
    w.full = env::var_os("QOIN_FULL").is_some();
    let rest: u64 = env::var("QOIN_REST_MS")
        .unwrap_or_default()
        .parse()
        .unwrap_or(0);
    let start = Instant::now();
    let mut hashes = 0u64;
    for i in 0..count {
        let tx = if i == 0 && args.len() == 5 {
            hex::encode(std::fs::read(&args[4])?)
        } else {
            "-".into()
        };
        let tone = std::env::var("QOIN_TONE").map_or(String::new(), |hz| format!(" {hz}"));
        let raw = rpc(port, &format!("template {} {tx}{tone}", args[2]))?;
        let mut b = Block::parse(&hex::decode(raw)?)?;
        if b.miner != miner || b.tx.as_ref().map_or("-".into(), |t| hex::encode(t.bytes())) != tx {
            return Err("template mismatch".into());
        }
        if qoin_consensus::phased(net) {
            let local: u16 = port
                .parse()
                .map_err(|_| "block rounds use this machine's node port; only --share works with HOST:PORT")?;
            let result = phase::run(local, b, &mut w, rest, |tick| {
                match tick {
                    phase::Tick::Phase(seed, second, sec, solved) if sec % 15 == 0 => println!(
                        "Part {} {}s / 150s | wave={} solved={}",
                        if second { "B solving" } else { "A writing" },
                        sec,
                        hex::encode(seed),
                        solved
                    ),
                    phase::Tick::Reveal(n) => println!("FrostSync candidate {n:016X}"),
                    phase::Tick::Hash => hashes += 1,
                    _ => {}
                }
                Ok(())
            })?;
            println!("{} {result} hashes={hashes}",status.split_whitespace().next().unwrap());
            continue;
        }
        loop {
            hashes += 1;
            if w.valid(&b.h, &net)? {
                break;
            }
            b.h.nonce = b.h.nonce.checked_add(1).ok_or("nonce exhausted")?;
            sleep(Duration::from_millis(rest));
        }
        let result = rpc(port, &format!("submit {}", hex::encode(b.bytes())))
            .map_err(|e| format!("rejected: {e}"))?;
        println!(
            "{} {} nonce={} hashes={} rate_mH_s={}",
            status.split_whitespace().next().unwrap(),
            result,
            b.h.nonce,
            hashes,
            u128::from(hashes) * 1_000_000 / start.elapsed().as_millis().max(1)
        );
        sleep(Duration::from_millis(rest));
    }
    Ok(())
}
