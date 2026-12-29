//! Which Frozen AI model can this device run, and how fast?
//!
//! Two answers. Without a model we can only estimate: write one word of
//! answer and a model reads its whole file from memory, so memory speed
//! divided by file size is roughly the best speed to expect. With a local
//! model server running, `Brain::speed` times a real answer instead.
use std::time::{Duration, Instant};

/// Frozen AI's tiers, from `frozen_ai/tiers.py`: Q4_K_M files.
pub struct Tier {
    pub name: &'static str,
    pub model: &'static str,
    /// Memory the whole model needs, in GB.
    pub ram: f64,
    /// What one token reads, in GB. The big model uses 3 of its 35 billion
    /// parameters at a time.
    pub reads: f64,
}
pub const TIERS: [Tier; 4] = [
    Tier {
        name: "nano",
        model: "Qwen3.5-0.8B",
        ram: 1.5,
        reads: 0.53,
    },
    Tier {
        name: "small",
        model: "Qwen3.5-2B",
        ram: 3.0,
        reads: 1.28,
    },
    Tier {
        name: "default",
        model: "Qwen3.5-9B",
        ram: 8.0,
        reads: 5.68,
    },
    Tier {
        name: "big",
        model: "Qwen4-35B-A3B",
        ram: 48.0,
        reads: 35.2 * 3.0 / 35.0,
    },
];
/// Slower than this and people read faster than the model writes.
pub const COMFORTABLE: f64 = 5.0;

impl Tier {
    /// The best speed to hope for, in tokens per second.
    pub fn estimate(&self, gb_per_second: f64) -> f64 {
        gb_per_second / self.reads
    }
    /// Does a model server's name for a model mean this one? Servers write
    /// `qwen3.5:2b`, `Qwen3.5-2B-Q4_K_M.gguf` and so on.
    pub fn is(&self, name: &str) -> bool {
        let plain = |s: &str| -> String {
            s.to_lowercase()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '.' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect()
        };
        let (name, model) = (plain(name), plain(self.model));
        name.match_indices(&model).any(|(i, _)| {
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
            edge(name[..i].chars().next_back()) && edge(name[i + model.len()..].chars().next())
        })
    }
}
/// The largest model that fits in memory at a comfortable speed. The estimate
/// is a ceiling, so it must be twice what we want. If none is
/// comfortable, the smallest that fits. `None` means pass requests on instead.
pub fn pick(ram_gb: f64, gb_per_second: f64) -> Option<&'static Tier> {
    let mut fits = TIERS.iter().filter(|t| t.ram <= ram_gb).collect::<Vec<_>>();
    let slowest = fits.first().copied();
    fits.retain(|t| t.estimate(gb_per_second) >= 2.0 * COMFORTABLE);
    fits.pop().or(slowest)
}

/// Total memory in GB.
pub fn ram_gb() -> Option<f64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0 / 1024.0)
}

/// How many GB a second all cores together can read, over about a second.
/// Uses 32 MB a core, more than most caches hold.
pub fn memory_gb_per_second() -> f64 {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let start = std::sync::Barrier::new(cores);
    std::thread::scope(|s| {
        let runs: Vec<_> = (0..cores)
            .map(|_| {
                s.spawn(|| {
                    let data = vec![3u64; 4 << 20];
                    start.wait();
                    let (begin, mut read) = (Instant::now(), 0u64);
                    while begin.elapsed() < Duration::from_secs(1) {
                        std::hint::black_box(data.iter().fold(0u64, |a, x| a.wrapping_add(*x)));
                        read += 8 * data.len() as u64;
                    }
                    read as f64 / 1e9 / begin.elapsed().as_secs_f64()
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap_or(0.0)).sum()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_what_fits_and_is_fast_enough() {
        let name = |ram, bw| pick(ram, bw).map(|t| t.name);
        assert_eq!(name(1.0, 50.0), None);
        assert_eq!(name(2.0, 10.0), Some("nano"));
        assert_eq!(name(2.0, 0.5), Some("nano"), "slow, but it runs");
        assert_eq!(name(8.0, 20.0), Some("small"), "9B fits but would crawl");
        assert_eq!(name(16.0, 80.0), Some("default"));
        assert_eq!(name(64.0, 40.0), Some("big"));
    }
    #[test]
    fn knows_models_by_their_server_names() {
        assert!(TIERS[1].is("qwen3.5:2b"));
        assert!(TIERS[1].is("unsloth/Qwen3.5-2B-GGUF"));
        assert!(TIERS[2].is("Qwen3.5-9B-Q4_K_M.gguf"));
        assert!(!TIERS[1].is("qwen3.5:32b") && !TIERS[1].is("qwen3.5:2bx"));
    }
}
