//! Block vectors for scripts/test-mainnet-acceptance.py.
//!
//! Mines a throwaway chain on the charter in QOIN_CHARTER (zero value, never
//! mainnet) and prints one "label height hex" line per block:
//!   main    an ordinary chain holding one matured, signed payment
//!   rival   a branch from block 1 that leaves the payment out
//!   bad:*   blocks that each break one rule, to send once `height` is next
//! Block times are in the past, so nothing waits. Keys are never written out.
use qoin_consensus::{Block, Payment, State, Verifier, NO_TONE};
use qoin_crypto::{create, lock, public, Secret, ML};
use qoin_primitives::{monetary::mainnet::COINBASE_MATURITY, tape_b::WaveHalf, Hash};

type R<T> = Result<T, Box<dyn std::error::Error>>;
/// Seconds between ordinary blocks: a little slow, as real mining always is here.
const PACE: u64 = 330;
const BLOCKS: u64 = COINBASE_MATURITY + 4;

struct Miner {
    worker: Verifier,
    hashes: u64,
}
impl Miner {
    /// Commit to the block's contents, then search. `good` false finds a nonce
    /// that misses the target instead.
    fn seal(&mut self, net: &Hash, b: &mut Block, good: bool) -> R<()> {
        b.seal([7; 32], WaveHalf::full(b.wave_seed(), false));
        b.h.nonce = 0;
        loop {
            self.hashes += 1;
            if self.worker.valid(&b.h, net)? == good {
                return Ok(());
            }
            b.h.nonce += 1;
        }
    }
    fn block(&mut self, s: &State, miner: Hash, tx: Option<Payment>, time: u64) -> R<Block> {
        let mut b = s.template(miner, tx, time)?;
        b.set_tone(4)?;
        if s.next == 0 {
            b.tune_genesis()?;
        }
        self.seal(&s.net, &mut b, true)?;
        Ok(b)
    }
}

fn show(label: &str, b: &Block) {
    println!("{label} {} {}", b.h.height, hex::encode(b.bytes()));
}
fn address(sk: &Secret) -> R<Hash> {
    Ok(lock(ML, &public(ML, sk)?)?)
}

fn main() -> R<()> {
    let charter = qoin_consensus::load_charter()?;
    let net = charter.network;
    let start = charter.not_before + 299;
    let mut m = Miner { worker: Verifier::default(), hashes: 0 };
    let (sk, thief) = (create(ML)?, create(ML)?);
    let (owner, payee) = (address(&sk)?, [9; 32]);
    let mut s = State::new(net);
    let (mut fork, mut input) = (None, [0; 32]);

    for height in 0..BLOCKS {
        let time = start + height * PACE;
        if height == 1 {
            // Each of these is properly sealed and mined, so only the named rule can refuse it.
            let good = m.block(&s, owner, None, time)?;
            let mut bad = |label: &str, change: &dyn Fn(&mut Block)| -> R<()> {
                let mut b = good.clone();
                change(&mut b);
                m.seal(&net, &mut b, true)?;
                show(label, &b);
                Ok(())
            };
            bad("bad:subsidy-one-atom-over", &|b| b.payout += 1)?;
            bad("bad:subsidy-one-atom-under", &|b| b.payout -= 1)?;
            bad("bad:less-than-300-seconds", &|b| b.h.timestamp = s.timestamp + 299)?;
            bad("bad:retired-signature-suite", &|b| b.h.active_suite_flags = 0x0101)?;
            bad("bad:easier-difficulty", &|b| b.h.compact_target_u64 = 0x207f_ffff)?;
            bad("bad:unknown-tone", &|b| b.tone = NO_TONE)?;
            let mut b = good.clone();
            m.seal(&net, &mut b, false)?;
            show("bad:proof-of-work", &b);
            // The same first block, made under the other private test network's rules.
            let other = State::new(qoin_consensus::rehearsal_id());
            let mut b = other.template(owner, None, start)?;
            b.set_tone(4)?;
            m.seal(&other.net, &mut b, true)?;
            show("bad:other-network", &b);
        }
        let mut tx = None;
        if height == COINBASE_MATURITY - 1 {
            let p = Payment::sine(&net, s.parent, &sk, input, payee, 100_000_000, 1000)?;
            show("bad:immature-coin", &m.block(&s, owner, Some(p), time)?);
        }
        if height == COINBASE_MATURITY {
            let pay = |net: &Hash, sk: &Secret, amount| Payment::sine(net, s.parent, sk, input, payee, amount, 1000);
            let good = pay(&net, &sk, 100_000_000)?;
            let mut broken = good.clone();
            broken.sig[100] ^= 1;
            let mut raised = good.clone();
            raised.amount += 1;
            let elsewhere = pay(&qoin_consensus::rehearsal_id(), &sk, 100_000_000)?;
            for (label, p) in [
                ("bad:broken-signature", broken),
                ("bad:amount-changed-after-signing", raised),
                ("bad:signed-by-someone-else", pay(&net, &thief, 100_000_000)?),
                ("bad:signed-for-other-network", elsewhere),
                ("bad:overspend", pay(&net, &sk, 1_337_013_370)?),
            ] {
                show(label, &m.block(&s, owner, Some(p), time)?);
            }
            tx = Some(good);
        }
        if height == COINBASE_MATURITY + 1 {
            let again = Payment::sine(&net, s.parent, &sk, input, payee, 1, 1000)?;
            show("bad:double-spend", &m.block(&s, owner, Some(again), time)?);
        }
        let b = m.block(&s, owner, tx, time)?;
        if height == 0 {
            input = b.reward_id(owner);
        }
        s = s.verify(&b, &mut m.worker)?;
        show("main", &b);
        if height == 1 {
            fork = Some(s.clone());
        }
    }

    // Someone who was not there writes a replacement history afterwards.
    let mut r = fork.ok_or("no fork point")?;
    let clock = std::time::Instant::now();
    m.hashes = 0;
    while r.chainwork <= s.chainwork {
        let b = m.block(&r, [8; 32], None, r.timestamp + 300)?;
        if b.h.timestamp > s.timestamp {
            break; // The replacement cannot catch up without dating blocks ahead.
        }
        r = r.verify(&b, &mut m.worker)?;
        show("rival", &b);
    }
    eprintln!(
        "payee={} main={} main-work={} rival={} rival-work={} rival-hashes={} rival-seconds={:.1}",
        hex::encode(payee), s.next, s.chainwork, r.next, r.chainwork, m.hashes, clock.elapsed().as_secs_f64()
    );
    Ok(())
}
