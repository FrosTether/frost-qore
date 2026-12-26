//! FMQRC002 (ML-DSA-87) is a candidate export only, not an alias for any prior format.
use super::*;
use qoin_primitives::mainnet_id;
const MAGIC: &[u8; 8] = b"FMQRC002";
pub const SIZE: usize = 42 + 40 + 4896 + 16;
pub fn open(b: &[u8], pass: &[u8]) -> R<Secret> {
    if b.starts_with(b"FMPROT01") {
        return Err("FMPROT01 prototype cannot be imported on mainnet");
    }
    if b.len() != SIZE || !b.starts_with(MAGIC) {
        return Err("Unsupported backup. Expected FrostMint RC FMQRC002");
    }
    if b[8..40] != mainnet_id() {
        return Err("Wrong QOIN network");
    }
    if b[40..42] != ML.to_be_bytes() {
        return Err("Unsupported signing suite");
    }
    let sk = Zeroizing::new(
        cipher(pass, &b[42..58])?
            .decrypt(
                (&b[58..82]).into(),
                Payload {
                    msg: &b[82..],
                    aad: &b[..42],
                },
            )
            .map_err(|_| "Wrong passphrase or corrupt backup")?,
    );
    let pk = public(ML, &sk)?;
    let probe = qoin_primitives::hash(&[b"QOIN_RC_KEY_CHECK", &pk]);
    qoin_crypto::check(ML, &pk, &probe, &qoin_crypto::sign(ML, &sk, &probe)?)?;
    Ok(sk)
}
pub fn export_new(pass: &[u8]) -> R<(Hash, Vec<u8>)> {
    let sk = create(ML)?;
    let mut random = [0; 40];
    OsRng.try_fill_bytes(&mut random).map_err(|_| "entropy")?;
    let mut b = [MAGIC.as_slice(), &mainnet_id(), &ML.to_be_bytes()].concat();
    let ct = cipher(pass, &random[..16])?
        .encrypt((&random[16..]).into(), Payload { msg: &sk, aad: &b })
        .map_err(|_| "encrypt")?;
    b.extend(random);
    b.extend(ct);
    let id = address(&sk)?;
    if inspect(&b, pass)? != id {
        return Err("receive ID mismatch");
    }
    Ok((id, b))
}
pub fn inspect(b: &[u8], p: &[u8]) -> R<Hash> {
    address(&open(b, p)?)
}
#[cfg(target_os = "android")]
#[no_mangle]
/// # Safety
/// JNI provides valid, disjoint buffers and 32 writable output bytes.
pub unsafe extern "C" fn fm_inspect(
    b: *const u8,
    n: usize,
    p: *const u8,
    m: usize,
    out: *mut u8,
) -> i32 {
    std::panic::catch_unwind(|| {
        let file = std::slice::from_raw_parts(b, n);
        if file.starts_with(b"FMPROT01") {
            return 2;
        }
        match inspect(file, std::slice::from_raw_parts(p, m)) {
            Ok(id) => {
                std::ptr::copy_nonoverlapping(id.as_ptr(), out, 32);
                0
            }
            Err(_) => 1,
        }
    })
    .unwrap_or(1)
}
