use qoin_consensus::{parse_hash, Block};
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use std::env;
mod web;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    if a.len() == 4 && a[1] == "--http" {
        return web::serve(&a[2], &a[3]);
    }
    if a.len() < 2 {
        return Err("icelynx [HOST:]PORT [HEIGHT | sync DEST_PORT] | icelynx --http LISTEN [HOST:]PORT".into());
    }
    let port = a[1].as_str();
    let status = rpc(port, "status")?;
    let fields: Vec<_> = status.split_whitespace().collect();
    if fields.len() != 7
        || !matches!(fields[0], "QDEV" | "QTST" | "QOIN-RC" | "OM-SHARED" | "OM-REHEARSAL" | "GENESIS-TEST")
    {
        return Err("bad status".into());
    }
    let net = parse_hash(fields[1])?;
    let count = fields[2].parse::<u64>()?;
    if count > 512 {
        return Err("outside development limit".into());
    }
    if matches!(fields[0], "OM-SHARED" | "OM-REHEARSAL" | "GENESIS-TEST") {
        return shared(port, &a, &fields, net, count);
    }
    if net == qoin_consensus::mainnet_id() || fields[0] == "QOIN-RC" {
        if fields[0] != "QOIN-RC" || net != qoin_consensus::mainnet_id() {
            return Err("wrong network".into());
        }
        if a.get(2).is_some_and(|s| s == "sync") {
            return Err("Frost.it is read-only on QOIN".into());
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
        let other = a.get(3).ok_or("destination")?.as_str();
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
            "tx={} input={} recipient={} amount={} fee={} suite=0104",
            hex::encode(t.id(&net)),
            hex::encode(t.input),
            hex::encode(t.recipient),
            display(t.amount),
            display(t.fee)
        )
    }
    Ok(())
}

/// Observer for the shared-reward networks. Replays every block from the
/// anchor, checks each Tape B record and the node's reported state, then lists
/// the chain as one line per block: who sealed it, how many partial-work shares
/// it carried and how the coinbase was split. Read-only: it never mines or relays.
fn shared(
    port: &str,
    a: &[String],
    fields: &[&str],
    net: qoin_primitives::Hash,
    count: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let expect = if fields[0] == "OM-SHARED" {
        qoin_consensus::om_id()
    } else if fields[0] == "GENESIS-TEST" {
        qoin_consensus::load_charter()?.network
    } else {
        qoin_consensus::rehearsal_id()
    };
    if net != expect {
        return Err("wrong network".into());
    }
    if a.get(2).is_some_and(|s| s == "sync") {
        return Err("Frost.it only observes shared-reward networks".into());
    }
    let pick = a.get(2).map(|n| n.parse::<u64>()).transpose()?;
    if pick.is_some_and(|h| h >= count) {
        return Err("unknown height".into());
    }
    let mut state = qoin_consensus::State::new(net);
    let mut verifier = qoin_consensus::Verifier::default();
    let mut tape = [0u8; 32];
    for height in 0..count {
        let b = Block::parse(&hex::decode(rpc(port, &format!("get {height}"))?)?)?;
        let next = state.verify(&b, &mut verifier)?;
        tape = qoin_primitives::tape_b::record(&b.wave_seed(), &tape).1;
        if hex::encode(tape) != rpc(port, &format!("tape {height}"))? {
            return Err("bad tape".into());
        }
        let mut owners = vec![b.miner];
        owners.extend(b.shares().iter().map(|s| s.owner));
        owners.extend(b.verifiers().iter().map(|v| v.owner));
        owners.sort_unstable();
        owners.dedup();
        let split: Vec<_> = owners
            .iter()
            .filter_map(|o| next.coins.get(&b.reward_id(*o)).map(|c| (o, c.value)))
            .collect();
        if pick.is_none() || pick == Some(height) {
            println!(
                "{} height={height} block={} sealed_by={}{} shares={} verifiers={} payout={} unlock={}",
                fields[0],
                hex::encode(b.h.block_id()),
                hex::encode(b.miner),
                tone(b.tone),
                b.shares().len(),
                b.verifiers().len(),
                display(b.payout),
                height + qoin_primitives::monetary::mainnet::COINBASE_MATURITY,
            );
            if pick.is_some() {
                for s in b.shares() {
                    println!("share owner={} nonce={}{}", hex::encode(s.owner), s.nonce, tone(s.tone));
                }
                for v in b.verifiers() {
                    println!("verifier owner={} nonce={}", hex::encode(v.owner), v.nonce);
                }
                for (owner, value) in &split {
                    println!("reward owner={} amount={}", hex::encode(owner), display(*value));
                }
                println!("reveal={:016X}", b.reveal());
                println!("wave_seed={}", hex::encode(b.wave_seed()));
            }
        }
        state = next;
    }
    if hex::encode(state.parent) != fields[3]
        || display(state.issued) != fields[4]
        || state.chainwork.to_string() != fields[5]
    {
        return Err("state mismatch".into());
    }
    println!("Verified {} blocks on {}", count, fields[0]);
    println!("{}", fields.join(" "));
    Ok(())
}

/// " tone=528Hz" for a recorded solfeggio, nothing when the network has none.
fn tone(t: u8) -> String {
    qoin_consensus::SOLFEGGIO.get(usize::from(t)).map_or(String::new(), |hz| format!(" tone={hz}Hz"))
}
