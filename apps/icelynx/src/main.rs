use qoin_consensus::{parse_hash, Block};
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use std::env;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    if a.len() < 2 {
        return Err("icelynx PORT [HEIGHT | sync DEST_PORT]".into());
    }
    let port = a[1].parse()?;
    let status = rpc(port, "status")?;
    let fields: Vec<_> = status.split_whitespace().collect();
    if fields.len() != 7 || !matches!(fields[0], "QDEV" | "QTST" | "QOIN-RC") {
        return Err("bad status".into());
    }
    let net = parse_hash(fields[1])?;
    let count = fields[2].parse::<u64>()?;
    if count > 512 {
        return Err("outside development limit".into());
    }
    if net == qoin_consensus::mainnet_id() || fields[0] == "QOIN-RC" {
        if fields[0] != "QOIN-RC" || net != qoin_consensus::mainnet_id() {
            return Err("wrong network".into());
        }
        if a.get(2).is_some_and(|s| s == "sync") {
            return Err("IceLynx is read-only on QOIN".into());
        }
        let mut state = qoin_consensus::State::new(net);
        let mut verifier = qoin_consensus::Verifier::default();
        let mut tape = [0u8; 32];
        for height in 0..count {
            let b = Block::parse(&hex::decode(rpc(port, &format!("get {height}"))?)?)?;
            state = state.verify(&b, &mut verifier)?;
            tape = qoin_primitives::tape_b::record(&b.wave_seed(), &tape).1;
            if hex::encode(tape) != rpc(port, &format!("tape {height}"))? {
                return Err("bad tape".into());
            }
        }
        if hex::encode(state.parent) != fields[3]
            || display(state.issued) != fields[4]
            || state.chainwork.to_string() != fields[5]
        {
            return Err("state mismatch".into());
        }
        if let Some(n) = a.get(2) {
            let h = n.parse::<u64>()?;
            if h >= count {
                return Err("unknown height".into());
            }
            println!(
                "Verified QOIN-RC through {} including height {h}",
                hex::encode(state.parent)
            );
        }
        println!("{status}");
        return Ok(());
    }
    if a.len() == 2 {
        println!("{status}");
        return Ok(());
    }
    if a[2] == "sync" {
        let other = a.get(3).ok_or("destination")?.parse()?;
        let target = rpc(other, "status")?;
        if target.split_whitespace().nth(1) != Some(fields[1]) {
            return Err("network mismatch".into());
        }
        for n in 0..count {
            let block = rpc(port, &format!("get {n}"))?;
            if rpc(other, &format!("get {n}")).as_ref() == Ok(&block) {
                continue;
            }
            match rpc(other, &format!("submit {block}")) {
                Ok(line) => println!("{line}"),
                Err(e) if e == "duplicate block" => {}
                Err(e) => return Err(e.into()),
            }
        }
        println!("{}", rpc(other, "status")?);
        return Ok(());
    }
    let n = a[2].parse::<u64>()?;
    let b = Block::parse(&hex::decode(rpc(port, &format!("get {n}"))?)?)?;
    println!(
        "{} height={} block={} coinbase={} payout={} tape_b={} target={:x} work={} header={}",
        fields[0],
        n,
        hex::encode(b.h.block_id()),
        hex::encode(b.coinbase(&net)),
        display(b.payout),
        rpc(port, &format!("tape {n}"))?,
        b.h.compact_target_u64,
        qoin_consensus::work(b.h.compact_target_u64).ok_or("target")?,
        hex::encode(b.h.to_bytes())
    );
    if net == qoin_consensus::qtst() {
        println!(
            "wave_seed={} challenge={} salt={}",
            hex::encode(b.wave_seed()),
            hex::encode(b.h.tx_merkle_root),
            hex::encode(b.salt)
        );
    }
    if let Some(t) = b.tx {
        if let Some((name, id)) = t.registration()? {
            println!("registered={} owner={}", name, hex::encode(id));
            return Ok(());
        }
        println!(
            "tx={} input={} recipient={} amount={} fee={} suite=0101",
            hex::encode(t.id(&net)),
            hex::encode(t.input),
            hex::encode(t.recipient),
            display(t.amount),
            display(t.fee)
        )
    }
    Ok(())
}
