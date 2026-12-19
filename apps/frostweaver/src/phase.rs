use qoin_consensus::{Block, EMPTY};
use qoin_p2p::rpc;
use qoin_pow::Worker;
use qoin_primitives::{tape_b::WaveHalf, Hash};
use std::{
    thread,
    time::{Duration, Instant},
};

pub enum Tick {
    Reveal(u64),
    Phase(Hash, bool, u32, bool),
    Hash,
    Check,
}
pub fn run(
    port: u16,
    mut block: Block,
    worker: &mut Worker,
    rest: u64,
    mut update: impl FnMut(Tick) -> Result<(), String>,
) -> Result<String, String> {
    let seed = block.wave_seed();
    let mut solved = false;
    for second in [false, true] {
        let start = Instant::now();
        let mut wave = WaveHalf::new(seed, second);
        let mut next_hash = start;
        for sec in 0..150 {
            update(Tick::Phase(seed, second, sec, solved))?;
            if second && sec >= 146 && solved {
                update(Tick::Reveal(block.reveal()))?;
            }
            wave.second();
            let deadline = start + Duration::from_secs(u64::from(sec) + 1);
            while Instant::now() < deadline {
                update(Tick::Check)?;
                if second && !solved && Instant::now() >= next_hash {
                    solved = worker.valid(&block.h, &block.wave_network())?;
                    update(Tick::Hash)?;
                    if solved && sec >= 146 {
                        update(Tick::Reveal(block.reveal()))?;
                    }
                    if !solved {
                        block.h.nonce = block.h.nonce.checked_add(1).ok_or("nonce exhausted")?;
                    }
                    next_hash = Instant::now() + Duration::from_millis(rest);
                } else {
                    thread::sleep(
                        Duration::from_millis(50)
                            .min(deadline.saturating_duration_since(Instant::now())),
                    );
                }
            }
        }
        update(Tick::Check)?;
        let digest = wave.finish();
        if !second {
            let raw = rpc(
                port,
                &format!("seal {} {}", hex::encode(seed), hex::encode(digest)),
            )?;
            let sealed = Block::parse(&hex::decode(raw).map_err(|e| e.to_string())?)?;
            if sealed.salt == EMPTY {
                return Err("missing challenge salt".into());
            }
            block.seal(sealed.salt, digest);
            if block.bytes() != sealed.bytes() {
                return Err("challenge changed".into());
            }
        } else {
            if !solved {
                return Err("No valid proof in Part B. No reward.".into());
            }
            return rpc(
                port,
                &format!(
                    "finish {} {}",
                    hex::encode(block.bytes()),
                    hex::encode(digest)
                ),
            );
        }
    }
    Err("incomplete".into())
}
