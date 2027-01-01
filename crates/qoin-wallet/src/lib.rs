use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305,
};
use qoin_crypto::{create, lock, public, Secret, ML};
use qoin_primitives::Hash;
use rand_core::{OsRng, RngCore};
use std::{fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt, path::Path};
use zeroize::Zeroizing;
type R<T> = Result<T, &'static str>;
const TAG: &[u8; 8] = b"QDEVSK02";
/// Retired ML-DSA-65 wallet tag, read only for importing old keys.
pub const LEGACY_TAG: &[u8; 8] = b"QDEVSK01";
/// QDEVSK02: tag 8 + salt 16 + nonce 24 + ML-DSA-87 secret 4896 + tag 16.
pub const WALLET: usize = 8 + 40 + 4896 + 16;
/// QDEVRK01: an offline recovery key, SLH-DSA-SHAKE-192s (secret 96 bytes).
pub const RECOVERY_TAG: &[u8; 8] = b"QDEVRK01";
pub const RECOVERY_WALLET: usize = 8 + 40 + 96 + 16;
fn wallet_len(tag: &[u8; 8]) -> usize {
    if tag == LEGACY_TAG { 4096 } else if tag == RECOVERY_TAG { RECOVERY_WALLET } else { WALLET }
}
fn suite(tag: &[u8; 8]) -> u16 {
    if tag == RECOVERY_TAG { qoin_crypto::SLH192 } else { ML }
}
pub fn password() -> R<Zeroizing<String>> {
    let p = Zeroizing::new(
        if std::env::var_os("QDEV_PASSWORD_PIPE").is_some() {
            use std::io::IsTerminal;
            if std::io::stdin().is_terminal() {
                return Err("pipe required");
            }
            rpassword::read_password_from_bufread(&mut std::io::stdin().lock())
        } else {
            rpassword::prompt_password("Wallet password: ")
        }
        .map_err(|_| "password input")?,
    );
    if p.len() < 12 {
        return Err("use 12+ bytes");
    }
    Ok(p)
}
fn cipher(p: &[u8], salt: &[u8]) -> R<XChaCha20Poly1305> {
    if p.len() < 12 {
        return Err("password too short");
    }
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65536, 3, 1, None).unwrap(),
    )
    .hash_password_into(p, salt, &mut *key)
    .map_err(|_| "KDF")?;
    Ok(XChaCha20Poly1305::new((&*key).into()))
}
pub fn save(file: &Path, bytes: &[u8]) -> R<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)
        .map_err(|_| "cannot create new file")?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| "write failed")
}
pub fn new(file: &Path, p: &[u8]) -> R<Hash> {
    create_encrypted(file, p, TAG)
}
fn create_encrypted(file: &Path, p: &[u8], tag: &[u8; 8]) -> R<Hash> {
    let suite = suite(tag);
    let sk = create(suite)?;
    let mut random = [0; 40];
    OsRng
        .try_fill_bytes(&mut random)
        .map_err(|_| "randomness")?;
    let encrypted = cipher(p, &random[..16])?
        .encrypt((&random[16..]).into(), Payload { msg: &sk, aad: tag })
        .map_err(|_| "encrypt")?;
    let owner = lock(suite, &public(suite, &sk)?)?;
    let bytes = [tag.as_slice(), &random, &encrypted].concat();
    let back = decrypt_bytes(&bytes, p, tag)?;
    if lock(suite, &public(suite, &back)?)? != owner {
        return Err("generated wallet failed recovery verification");
    }
    save(file, &bytes)?;
    Ok(owner)
}
pub fn address(sk: &Secret) -> R<Hash> {
    lock(ML, &public(ML, sk)?)
}
/// Address of a retired QDEVSK01 (ML-DSA-65) key, for import screens only.
pub fn legacy_address(file: &[u8], p: &[u8]) -> R<Hash> {
    let sk = decrypt_bytes(file, p, LEGACY_TAG)?;
    lock(qoin_crypto::ML65, &public(qoin_crypto::ML65, &sk)?)
}
pub fn unlock(file: &Path, p: &[u8]) -> R<Secret> {
    decrypt(file, p, TAG)
}
fn decrypt(file: &Path, p: &[u8], tag: &[u8; 8]) -> R<Secret> {
    if file.metadata().map_err(|_| "missing wallet")?.len() != wallet_len(tag) as u64 {
        return Err("wallet size");
    }
    let b = std::fs::read(file).map_err(|_| "wallet file")?;
    decrypt_bytes(&b, p, tag)
}
fn decrypt_bytes(b: &[u8], p: &[u8], tag: &[u8; 8]) -> R<Secret> {
    if b.len() != wallet_len(tag) || &b[..8] != tag {
        return Err("wrong wallet format");
    }
    let plain = cipher(p, &b[8..24])?
        .decrypt(
            (&b[24..48]).into(),
            Payload {
                msg: &b[48..],
                aad: tag,
            },
        )
        .map_err(|_| "wrong password or corrupt backup")?;
    Ok(Zeroizing::new(plain))
}
/// Make an offline recovery key (SLH-DSA-SHAKE-192s). Returns its lock, the
/// value a spending or payout key names in its guard record.
pub fn new_recovery(file: &Path, p: &[u8]) -> R<Hash> {
    create_encrypted(file, p, RECOVERY_TAG)
}
pub fn unlock_recovery(file: &Path, p: &[u8]) -> R<Secret> {
    decrypt(file, p, RECOVERY_TAG)
}
pub fn recovery_address(sk: &Secret) -> R<Hash> {
    lock(qoin_crypto::SLH192, &public(qoin_crypto::SLH192, sk)?)
}
/// Copy a recovery key file after checking that it opens with the password.
pub fn backup_recovery(src: &Path, dst: &Path, p: &[u8]) -> R<Hash> {
    let id = recovery_address(&unlock_recovery(src, p)?)?;
    save(dst, &std::fs::read(src).map_err(|_| "backup")?)?;
    if recovery_address(&unlock_recovery(dst, p)?)? != id {
        return Err("backup changed");
    }
    Ok(id)
}
pub fn restore(src: &Path, dst: &Path, p: &[u8]) -> R<Hash> {
    let sk = unlock(src, p)?;
    let id = address(&sk)?;
    save(dst, &std::fs::read(src).map_err(|_| "backup")?)?;
    if address(&unlock(dst, p)?)? != id {
        return Err("backup changed");
    }
    Ok(id)
}

const ID_TAG: &[u8; 8] = b"QDEVid01";
pub fn new_identity(file: &Path, pass: &[u8]) -> R<Hash> {
    create_encrypted(file, pass, ID_TAG)
}
pub fn identity(file: &Path, pass: &[u8]) -> R<Secret> {
    decrypt(file, pass, ID_TAG)
}

// The authenticated payload contains a fixed 32-byte name and a complete
// original encrypted wallet. No password or plaintext spend key is serialized.
const BACKUP: &[u8; 8] = b"QTSTBK02";
const SIZE: usize = 8 + 40 + 32 + WALLET + 16;
fn open_bundle(file: &Path, p: &[u8]) -> R<(Hash, Hash, Vec<u8>)> {
    let b = read_exact_file(file, SIZE)?;
    if &b[..8] != BACKUP {
        return Err("wrong bundle format");
    }
    let plain = cipher(p, &b[8..24])?
        .decrypt(
            (&b[24..48]).into(),
            Payload {
                msg: &b[48..],
                aad: BACKUP,
            },
        )
        .map_err(|_| "wrong password or damaged bundle")?;
    let wallet = plain[32..].to_vec();
    let owner = address(&decrypt_bytes(&wallet, p, TAG)?)?;
    Ok((owner, plain[..32].try_into().unwrap(), wallet))
}
fn read_exact_file(path: &Path, n: usize) -> R<Vec<u8>> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|_| "cannot open file")?;
    if !f
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() == n as u64)
    {
        return Err("wrong file size");
    }
    let mut bytes = vec![0; n];
    f.take(n as u64)
        .read_exact(&mut bytes)
        .map_err(|_| "read failed")?;
    Ok(bytes)
}
pub fn backup_named(src: &Path, dst: &Path, p: &[u8], owner: Hash, name: Hash) -> R<()> {
    let wallet = read_exact_file(src, WALLET)?;
    if address(&decrypt_bytes(&wallet, p, TAG)?)? != owner {
        return Err("handle belongs to a different wallet");
    }
    let mut salt_nonce = [0; 40];
    OsRng
        .try_fill_bytes(&mut salt_nonce)
        .map_err(|_| "randomness")?;
    let sealed = cipher(p, &salt_nonce[..16])?
        .encrypt(
            (&salt_nonce[16..]).into(),
            Payload {
                msg: &[name.as_slice(), &wallet].concat(),
                aad: BACKUP,
            },
        )
        .map_err(|_| "backup encryption")?;
    save(dst, &[BACKUP.as_slice(), &salt_nonce, &sealed].concat())?;
    if open_bundle(dst, p)? != (owner, name, wallet) {
        return Err("backup verification failed");
    }
    Ok(())
}
pub fn recover_named(src: &Path, dst: &Path, p: &[u8]) -> R<(Hash, String)> {
    let (owner, name, wallet) = open_bundle(src, p)?;
    let label = std::str::from_utf8(&name)
        .map_err(|_| "invalid label")?
        .trim_end_matches('\0');
    if label.is_empty()
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err("invalid label");
    }
    save(dst, &wallet)?;
    if address(&unlock(dst, p)?)? != owner {
        return Err("restored key mismatch");
    }
    Ok((owner, format!("{label}.qoin.me")))
}

#[cfg(feature = "mobile")]
mod mobile;

pub mod frostmint;
