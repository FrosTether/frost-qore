//! Small owning Linux binding to the pinned upstream RandomX C ABI.
use qoin_primitives::{hash, header::TapeAHeader, Hash};
use std::{
    ffi::{c_uint, c_ulong, c_void},
    ptr::null_mut,
};
type Ptr = *mut c_void;
const V2: c_uint = 128;
extern "C" {
    fn randomx_get_flags() -> c_uint;
    fn randomx_alloc_cache(f: c_uint) -> Ptr;
    fn randomx_init_cache(c: Ptr, key: *const u8, len: usize);
    fn randomx_release_cache(c: Ptr);
    fn randomx_alloc_dataset(f: c_uint) -> Ptr;
    fn randomx_dataset_item_count() -> c_ulong;
    fn randomx_init_dataset(d: Ptr, c: Ptr, start: c_ulong, count: c_ulong);
    fn randomx_release_dataset(d: Ptr);
    fn randomx_create_vm(f: c_uint, c: Ptr, d: Ptr) -> Ptr;
    fn randomx_calculate_hash(vm: Ptr, input: *const u8, len: usize, out: *mut u8);
    fn randomx_destroy_vm(vm: Ptr);
}
pub struct Engine {
    vm: Ptr,
    cache: Ptr,
    data: Ptr,
}
impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: each allocated handle belongs to this instance. VM holds non-owning references.
        unsafe {
            if !self.vm.is_null() {
                randomx_destroy_vm(self.vm)
            }
            if !self.data.is_null() {
                randomx_release_dataset(self.data)
            }
            if !self.cache.is_null() {
                randomx_release_cache(self.cache)
            }
        }
    }
}
impl Engine {
    pub fn new(seed: &[u8], full: bool) -> Result<Self, &'static str> {
        if seed.is_empty() {
            return Err("empty seed");
        }
        // SAFETY: pinned 2.0.1 flags, valid buffers, checked native allocations.
        unsafe {
            let flags = randomx_get_flags() & (2 | 8 | 96);
            let mut e = Self {
                vm: null_mut(),
                cache: randomx_alloc_cache(flags & (8 | 96)),
                data: null_mut(),
            };
            if e.cache.is_null() {
                return Err("cache unavailable");
            }
            randomx_init_cache(e.cache, seed.as_ptr(), seed.len());
            let mut vmflags = V2 | (flags & (2 | 8));
            if flags & 8 != 0 {
                vmflags |= 16;
            }
            if full {
                e.data = randomx_alloc_dataset(0);
                if e.data.is_null() {
                    return Err("dataset unavailable");
                }
                randomx_init_dataset(e.data, e.cache, 0, randomx_dataset_item_count());
                randomx_release_cache(e.cache);
                e.cache = null_mut();
                vmflags |= 4;
            }
            e.vm = randomx_create_vm(vmflags, e.cache, e.data);
            if e.vm.is_null() {
                return Err("VM unavailable");
            }
            Ok(e)
        }
    }
    pub fn calculate(&mut self, bytes: &[u8]) -> Hash {
        let mut out = [0; 32];
        // SAFETY: exclusive VM access, input and output stay live throughout the call.
        unsafe { randomx_calculate_hash(self.vm, bytes.as_ptr(), bytes.len(), out.as_mut_ptr()) }
        out
    }
}
pub const DOMAIN: &[u8] = b"WAVENOTE_QOIN_RX2_V1";
pub const BITS: u64 = 0x207fffff;
pub fn target(bits: u64) -> Option<Hash> {
    // One accepted encoding on QDEV. Reject all aliases.
    if bits != BITS {
        return None;
    }
    let mut b = [0; 32];
    b[..3].copy_from_slice(&[127, 255, 255]);
    Some(b)
}
#[derive(Default)]
pub struct Worker {
    engine: Option<(Hash, Engine)>,
    pub full: bool,
}
impl Worker {
    pub fn digest(&mut self, h: &TapeAHeader, network: &Hash) -> Result<Hash, &'static str> {
        let seed = hash(&[DOMAIN, b"SEED", network, &(h.height / 2048).to_le_bytes()]);
        if self.engine.as_ref().map(|e| e.0) != Some(seed) {
            self.engine = None;
            self.engine = Some((seed, Engine::new(&seed, self.full)?));
        }
        Ok(self
            .engine
            .as_mut()
            .unwrap()
            .1
            .calculate(&[DOMAIN, &h.to_bytes()].concat()))
    }
    pub fn valid(&mut self, h: &TapeAHeader, network: &Hash) -> Result<bool, &'static str> {
        let bound = if *network == qtst()
            || *network == qoin_primitives::mainnet_id()
            || *network == qoin_primitives::om::network()
            || *network == qoin_primitives::om::rehearsal_network()
            || Some(*network) == qoin_primitives::genesis::network()
        {
            decode(h.compact_target_u64)
        } else {
            target(h.compact_target_u64)
        }
        .ok_or("bad target")?;
        Ok(self.digest(h, network)? <= bound)
    }
}
// Zero-issuance network anchor. The first rewarded block is height zero.
pub fn qtst() -> Hash {
    hash(&[b"QOIN/QTST/v6/frostsync40/1337013370/1797465600/201fffff/300/172800/spend-window-3/sine-window-288"])
}
pub const START: u64 = 0x201fffff;
pub const FLOOR: u64 = 0x1d010000; // 2^224, bounded private test difficulty
pub fn encode(t: Hash) -> u64 {
    let Some(mut i) = t.iter().position(|&v| v != 0) else {
        return 0;
    };
    if t[i] >= 128 {
        if i == 0 {
            return 0;
        }
        i -= 1;
    }
    if i > 29 {
        return 0;
    }
    ((32 - i) as u64) << 24 | u32::from_be_bytes([0, t[i], t[i + 1], t[i + 2]]) as u64
}
pub fn decode(bits: u64) -> Option<Hash> {
    if !(FLOOR..=BITS).contains(&bits) || bits & 0x00800000 != 0 {
        return None;
    }
    let i = 32 - (bits >> 24) as usize;
    let mut out = [0; 32];
    out[i..i + 3].copy_from_slice(&bits.to_be_bytes()[5..]);
    (encode(out) == bits).then_some(out)
}
pub fn work(bits: u64) -> Option<u64> {
    let target = decode(bits)?;
    // All allowed targets are H*2^192. The quotient is below 2^32.
    // For exact division the +1 in the denominator costs one unit.
    // Otherwise the remainder is at least 2^192, larger than the quotient.
    Some(u64::MAX / u64::from_be_bytes(target[..8].try_into().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upstream() {
        let mut vm = Engine::new(
            b"test key 000",
            std::env::var_os("QOIN_RX_FULL_TEST").is_some(),
        )
        .unwrap();
        for (x, y) in [
            (
                "This is a test",
                "22ec6b861b3eb23686b2efbad69513c967ecfce80983df66c9c5b4fbfb4cdb6f",
            ),
            (
                "Lorem ipsum dolor sit amet",
                "9e2c772c12fd48f93c14c97fdc89d556264d9100597023f44d9163e279012ecf",
            ),
            (
                "sed do eiusmod tempor incididunt ut labore et dolore magna aliqua",
                "4d6b063a1a603751d525f18a171336a4002f2f06df6c17e4b25fe17e17796e42",
            ),
        ] {
            assert_eq!(hex::encode(vm.calculate(x.as_bytes())), y);
        }
    }
}
