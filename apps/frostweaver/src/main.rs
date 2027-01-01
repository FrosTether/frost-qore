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
type R<T> = Result<T, Box<dyn std::error::Error>>;

fn random_nonce() -> R<u64> {
    let mut nonce = [0u8; 8];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut nonce)?;
    Ok(u64::from_le_bytes(nonce))
}

fn network(port: &str) -> R<qoin_primitives::Hash> {
    Ok(parse_hash(rpc(port, "status")?.split_whitespace().nth(1).ok_or("network")?)?)
}

/// Search with `step` until it finds a proof (true) or the node's job changes (false).
fn search(port: &str, command: &str, job: &str, mut step: impl FnMut() -> R<bool>) -> R<bool> {
    let mut poll = Instant::now();
    while !step()? {
        if poll.elapsed() >= Duration::from_secs(2) {
            if rpc(port, command)? != job {
                return Ok(false);
            }
            poll = Instant::now();
        }
    }
    Ok(true)
}

/// Run `round` once, or keep going through new blocks and lost connections.
/// Pause between proofs so a finished set of 32 does not flood the node.
fn repeat(forever: bool, mut round: impl FnMut() -> R<bool>) -> R<()> {
    loop {
        match round() {
            Ok(true) if !forever => return Ok(()),
            Ok(false) if !forever => return Err("the chain moved on; try again".into()),
            Err(e) if !forever => return Err(e),
            Ok(_) => sleep(Duration::from_millis(250)),
            Err(e) => {
                println!("waiting: {e}");
                sleep(Duration::from_secs(5));
            }
        }
    }
}

/// Listener shares: they split 65% of each reward.
fn share(port: &str, lock: &str, hz: Option<&str>, forever: bool) -> R<()> {
    let owner = parse_hash(lock)?;
    let tone = match hz {
        Some(hz) => qoin_consensus::SOLFEGGIO.iter().position(|t| t.to_string() == hz).ok_or("pick one of the nine solfeggio tones in Hz")? as u8,
        None => qoin_consensus::NO_TONE,
    };
    let tail = hz.map_or(String::new(), |hz| format!(" {hz}"));
    let mut worker = Worker::default();
    repeat(forever, || {
        let net = network(port)?;
        if !qoin_consensus::shared_network(net) {
            return Err("node is not on a shared-reward network".into());
        }
        let job = rpc(port, "share-job")?;
        let fields: Vec<_> = job.split_whitespace().collect();
        let [parent, height, bits] = fields.as_slice() else { return Err("invalid share job".into()) };
        let (tip, index, target) = (parse_hash(parent)?, height.parse()?, bits.parse()?);
        let mut share = qoin_consensus::Share { owner, nonce: random_nonce()?, tone };
        let found = search(port, "share-job", &job, || {
            let ok = share.valid_on(net, tip, index, target, &mut worker)?;
            if !ok { share.nonce = share.nonce.wrapping_add(1); }
            Ok(ok)
        })?;
        if found {
            println!("block {height}: {}", rpc(port, &format!("share {parent} {lock} {}{tail}", share.nonce))?);
        }
        Ok(found)
    })
}

/// Icelinker: rebuild the parent block's five-minute sine here, then find
/// proofs bound to it. They split 20% of each reward by proofs found.
fn verify(port: &str, lock: &str, forever: bool) -> R<()> {
    let owner = parse_hash(lock)?;
    let mut worker = Worker::default();
    let mut rebuilt: Option<(String, qoin_primitives::Hash)> = None;
    repeat(forever, || {
        let job = rpc(port, "verify-job")?;
        let fields: Vec<_> = job.split_whitespace().collect();
        let [parent, height, bits, node_sine] = fields.as_slice() else { return Err("invalid verify job".into()) };
        let index: u64 = height.parse()?;
        if index == 0 { return Err("nothing to verify before the first block".into()); }
        let sine = match &rebuilt {
            Some((p, sine)) if p == parent => *sine,
            _ => {
                let prev = Block::parse(&hex::decode(rpc(port, &format!("get {}", index - 1))?)?)?;
                if hex::encode(prev.h.block_id()) != *parent { return Ok(false); }
                let started = Instant::now();
                let sine = qoin_consensus::sine_digest(&prev.wave_seed());
                println!("Rebuilt the sine of block {} in {:.1}s: {}", index - 1, started.elapsed().as_secs_f32(), hex::encode(sine));
                rebuilt = Some((parent.to_string(), sine));
                sine
            }
        };
        if hex::encode(sine) != *node_sine { return Err("this node's sine does not match the one rebuilt here".into()); }
        let net = network(port)?;
        let (tip, target) = (parse_hash(parent)?, bits.parse()?);
        let mut v = qoin_consensus::Verify { owner, nonce: random_nonce()? };
        let found = search(port, "verify-job", &job, || {
            let ok = v.valid_on(net, tip, sine, index, target, &mut worker)?;
            if !ok { v.nonce = v.nonce.wrapping_add(1); }
            Ok(ok)
        })?;
        if found {
            println!("block {height}: {}", rpc(port, &format!("verify {parent} {lock} {}", v.nonce))?);
        }
        Ok(found)
    })
}

/// Write one block's sine to stdout as raw 48 kHz stereo 16-bit PCM, for a player.
/// The samples are rebuilt here from the block; no audio is downloaded.
fn listen(port: &str, height: &str) -> R<()> {
    let height: u64 = height.parse()?;
    let block = Block::parse(&hex::decode(rpc(port, &format!("get {height}"))?)?)?;
    if block.h.height != height { return Err("the node sent a different block".into()); }
    let out = std::io::BufWriter::with_capacity(1 << 16, std::io::stdout().lock());
    qoin_primitives::tape_b::write_pcm(out, &block.wave_seed(), qoin_primitives::tape_b::DURATION_SECS)?;
    Ok(())
}

fn main() -> R<()> {
    let args: Vec<_> = env::args().collect();
    if !(4..=5).contains(&args.len()) {
        return Err("frostweaver [HOST:]PORT LOCK COUNT [PAYMENT_FILE]|--share [HZ]|--weave [HZ]|--verify|--icelink   or   frostweaver [HOST:]PORT HEIGHT --listen   (QOIN_TONE=HZ names the winner's solfeggio on OM-REHEARSAL)".into());
    }
    let port = args[1].as_str();
    if env::var_os("QOIN_CHARTER").is_some() {
        qoin_consensus::load_charter()?;
    }
    match args[3].as_str() {
        "--share" => return share(port, &args[2], args.get(4).map(String::as_str), false),
        "--weave" => return share(port, &args[2], args.get(4).map(String::as_str), true),
        "--verify" if args.len() == 4 => return verify(port, &args[2], false),
        "--icelink" if args.len() == 4 => return verify(port, &args[2], true),
        "--listen" if args.len() == 4 => return listen(port, &args[2]),
        _ => {}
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
        let carried = match (&b.tx, &b.recovery) {
            (Some(t), _) => hex::encode(t.bytes()),
            (None, Some(r)) => hex::encode(r.bytes()),
            (None, None) => "-".into(),
        };
        if b.miner != miner || carried != tx {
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
