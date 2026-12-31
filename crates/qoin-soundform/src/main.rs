use qoin_consensus::{genesis_network, mainnet_id, om_id, rehearsal_id};
use qoin_crypto::{create, public, Secret, ML, ML65, SLH128, SLH192};
use qoin_pow::qtst;
use qoin_primitives::tape_b::{wav_header, write_pcm, DURATION_SECS};
use qoin_soundform::{
    container::{Codec, Container, MAX_BYTES},
    flac, opus, verify, Hash,
};
use std::{
    env,
    fs::{File, OpenOptions},
    io::{Read, Write},
    process::ExitCode,
};
use zeroize::Zeroizing;

const USAGE: &str = "FrostChain containers. Offline: it can't tell whether a block is on the chain.

soundform pack BLOCK OUT [--flac] [--opus]   BLOCK is a block file, raw or hex
soundform verify FILE [--block ID] [--signer LOCK]
soundform audio FILE OUT.wav|OUT.flac|OUT.opus   made again from the seed
soundform strip FILE OUT [--payload]         drop the audio, and the block too
soundform key SUITE KEYFILE                  a signing key for containers only
soundform sign FILE KEYFILE OUT

SUITE: ml-dsa-65, ml-dsa-87, slh-dsa-128s or slh-dsa-192s
Existing files are never overwritten.";

const SUITES: [(&str, u16); 4] = [
    ("ml-dsa-65", ML65),
    ("ml-dsa-87", ML),
    ("slh-dsa-128s", SLH128),
    ("slh-dsa-192s", SLH192),
];

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn read(path: &str, limit: usize) -> Res<Vec<u8>> {
    let mut data = vec![];
    File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data))
        .map_err(|e| format!("{path}: {e}"))?;
    if data.len() > limit {
        return Err(format!("{path}: file is too large").into());
    }
    Ok(data)
}
fn write(path: &str, data: &[u8]) -> Res<()> {
    let mut f = File::create_new(path).map_err(|e| format!("{path}: {e}"))?;
    f.write_all(data)?;
    Ok(())
}
fn open(path: &str) -> Res<Container> {
    Ok(Container::parse(&read(path, MAX_BYTES)?)?)
}
fn hash(text: &str) -> Res<Hash> {
    Ok(hex::decode(text)?
        .try_into()
        .map_err(|_| "expected 32 bytes of hex")?)
}
fn suite_name(suite: u16) -> &'static str {
    SUITES
        .iter()
        .find(|s| s.1 == suite)
        .map_or("unknown", |s| s.0)
}
/// Say what a network is, so test data is never mistaken for a live coin.
fn network_name(net: Hash) -> &'static str {
    match net {
        n if n == mainnet_id() => "QOIN candidate, not launched",
        n if n == qtst() => "QTST, private test",
        n if n == rehearsal_id() => "OM-REHEARSAL, zero-value test",
        n if n == om_id() => "OM anchor, not a live network",
        n if genesis_network(n) => "charter chain, private test",
        _ => "unknown",
    }
}
/// Every option must be known, so a typo never skips a check.
fn options(args: &[&str], known: &[&str]) -> Res<()> {
    match args.iter().find(|a| !known.contains(a)) {
        Some(a) => Err(format!("unknown option {a}").into()),
        None => Ok(()),
    }
}

fn pack(block: &str, out: &str, args: &[&str]) -> Res<()> {
    options(args, &["--flac", "--opus"])?;
    let raw = read(block, 1 << 20)?;
    let raw = match std::str::from_utf8(&raw)
        .ok()
        .and_then(|text| hex::decode(text.trim()).ok())
    {
        Some(bytes) => bytes,
        None => raw,
    };
    let mut c = Container::from_block(&raw)?;
    if args.contains(&"--flac") {
        c.attach(Codec::Flac, flac::encode(&c.header.seed)?)?;
    }
    if args.contains(&"--opus") {
        c.attach(Codec::Opus, opus::encode(&c.header.seed)?)?;
    }
    write(out, &c.bytes())?;
    println!("container={}", hex::encode(c.id()));
    Ok(())
}

fn check(file: &str, args: &[&str]) -> Res<()> {
    let (mut block, mut signers) = (None, vec![]);
    for pair in args.chunks(2) {
        match pair {
            ["--block", id] => block = Some(hash(id)?),
            ["--signer", lock] => signers.push(hash(lock)?),
            _ => return Err(format!("unknown or incomplete option {}", pair[0]).into()),
        }
    }
    let c = open(file)?;
    let report = verify(&c)?;
    if block.is_some_and(|b| b != report.block) {
        return Err("container holds a different block".into());
    }
    if let Some(lock) = signers
        .iter()
        .find(|l| !report.signers.iter().any(|s| s.1 == **l))
    {
        return Err(format!("no signature by {}", hex::encode(lock)).into());
    }
    println!("container={}", hex::encode(report.id));
    println!(
        "network={} ({})",
        hex::encode(c.header.network),
        network_name(c.header.network)
    );
    println!("height={}", c.header.height);
    println!("previous={}", hex::encode(c.header.previous));
    println!("block={}", hex::encode(report.block));
    println!("fingerprint={}", hex::encode(report.fingerprint));
    println!(
        "block_data={}",
        if report.block_checked {
            "matches"
        } else {
            "pruned"
        }
    );
    println!("flac={}", if report.flac { "exact" } else { "none" });
    match report.opus {
        Some(s) => println!("opus=listening-copy similarity={s:.4}"),
        None => println!("opus=none"),
    }
    for (suite, lock) in &report.signers {
        println!("signed_by={} {}", suite_name(*suite), hex::encode(lock));
    }
    println!("on_chain=not_checked");
    Ok(())
}

fn audio(file: &str, out: &str) -> Res<()> {
    let c = open(file)?;
    verify(&c)?;
    let seed = c.header.seed;
    let data = match out.rsplit('.').next() {
        Some("flac") => flac::encode(&seed)?,
        Some("opus") => opus::encode(&seed)?,
        Some("wav") => {
            let mut wav = wav_header(DURATION_SECS).ok_or("length")?.to_vec();
            write_pcm(&mut wav, &seed, DURATION_SECS)?;
            wav
        }
        _ => return Err("name the output .wav, .flac or .opus".into()),
    };
    write(out, &data)
}

fn strip(file: &str, out: &str, args: &[&str]) -> Res<()> {
    options(args, &["--payload"])?;
    let mut c = open(file)?;
    c.strip_audio();
    if !args.is_empty() {
        c.prune_payload();
    }
    write(out, &c.bytes())
}

/// Key file: suite number, then the secret key.
fn new_key(suite: &str, path: &str) -> Res<()> {
    let suite = SUITES
        .iter()
        .find(|s| s.0 == suite)
        .ok_or("unknown suite")?
        .1;
    let secret = create(suite)?;
    let mut file = OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    let mut file = file.open(path).map_err(|e| format!("{path}: {e}"))?;
    file.write_all(&suite.to_le_bytes())?;
    file.write_all(&secret)?;
    println!(
        "signer={}",
        hex::encode(qoin_crypto::lock(suite, &public(suite, &secret)?)?)
    );
    Ok(())
}
fn sign(file: &str, key: &str, out: &str) -> Res<()> {
    let key = Zeroizing::new(read(key, 1 << 16)?);
    let (suite, secret) = key.split_first_chunk().ok_or("not a key file")?;
    let mut c = open(file)?;
    c.sign(u16::from_le_bytes(*suite), &Secret::new(secret.to_vec()))?;
    write(out, &c.bytes())
}

fn run(args: &[&str]) -> Res<()> {
    match args {
        ["pack", block, out, rest @ ..] => pack(block, out, rest),
        ["verify", file, rest @ ..] => check(file, rest),
        ["audio", file, out] => audio(file, out),
        ["strip", file, out, rest @ ..] => strip(file, out, rest),
        ["key", suite, path] => new_key(suite, path),
        ["sign", file, key, out] => sign(file, key, out),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    if env::var_os("QOIN_CHARTER").is_some() {
        if let Err(e) = qoin_consensus::load_charter() {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    }
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
