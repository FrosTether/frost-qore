//! The FroZen formats, byte-compatible with `frozen_ai/seal.py` in
//! FrosTether/frozen-ai: FZPK1 public keys, FZKX1 handshakes (X25519 +
//! ML-KEM-768 through HKDF-SHA256) and FZ1 boxes (AES-256-GCM).
use crate::{random, same, R};
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm,
};
use fips203::{ml_kem_768 as kem, traits::*};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

pub type Key = Zeroizing<[u8; 32]>;
pub const PUB: usize = 5 + 32 + 1184;
pub const KX: usize = 5 + 32 + 1088;
const SCRYPT_LOG2: u8 = 15;

/// Long-term or short-lived pairing keys: X25519 plus an ML-KEM-768 seed.
pub struct Identity {
    raw: Zeroizing<[u8; 96]>,
    x: StaticSecret,
    dk: kem::DecapsKey,
    public: Vec<u8>,
}
impl Identity {
    pub fn generate() -> Self {
        Self::from_bytes(&random())
    }
    /// X25519 secret (32 bytes), then the ML-KEM seed (64 bytes).
    pub fn from_bytes(raw: &[u8; 96]) -> Self {
        let part = |i: usize| <[u8; 32]>::try_from(&raw[i..i + 32]).unwrap();
        let x = StaticSecret::from(part(0));
        let (ek, dk) = kem::KG::keygen_from_seed(part(32), part(64));
        let public = [
            b"FZPK1",
            &PublicKey::from(&x).to_bytes()[..],
            &ek.into_bytes(),
        ]
        .concat();
        Self {
            raw: Zeroizing::new(*raw),
            x,
            dk,
            public,
        }
    }
    pub fn to_bytes(&self) -> &[u8; 96] {
        &self.raw
    }
    pub fn public(&self) -> &[u8] {
        &self.public
    }
    /// Finish a pairing from the other side's handshake.
    pub fn accept(&self, kx: &[u8]) -> R<Key> {
        if kx.len() != KX || &kx[..5] != b"FZKX1" {
            return Err("not a FroZen handshake".into());
        }
        let xs = self
            .x
            .diffie_hellman(&PublicKey::from(<[u8; 32]>::try_from(&kx[5..37]).unwrap()));
        if !xs.was_contributory() {
            return Err("weak X25519 key".into());
        }
        let ct = kem::CipherText::try_from_bytes(kx[37..].try_into().unwrap())?;
        let ks = Zeroizing::new(self.dk.try_decaps(&ct)?.into_bytes());
        Ok(channel(xs.as_bytes(), &ks, &self.public, kx))
    }
}
/// Start a pairing with someone's public key: the channel key and the bytes to send them.
pub fn join(public: &[u8]) -> R<(Key, Vec<u8>)> {
    if public.len() != PUB || &public[..5] != b"FZPK1" {
        return Err("not a FroZen public key".into());
    }
    let eph = StaticSecret::from(random::<32>());
    let xs = eph.diffie_hellman(&PublicKey::from(
        <[u8; 32]>::try_from(&public[5..37]).unwrap(),
    ));
    if !xs.was_contributory() {
        return Err("weak X25519 key".into());
    }
    let (ks, ct) =
        kem::EncapsKey::try_from_bytes(public[37..].try_into().unwrap())?.try_encaps()?;
    let ks = Zeroizing::new(ks.into_bytes());
    let kx = [
        b"FZKX1",
        &PublicKey::from(&eph).to_bytes()[..],
        &ct.into_bytes(),
    ]
    .concat();
    Ok((channel(xs.as_bytes(), &ks, public, &kx), kx))
}
fn channel(xs: &[u8; 32], ks: &[u8; 32], public: &[u8], kx: &[u8]) -> Key {
    let bind = Sha256::new()
        .chain_update(public)
        .chain_update(kx)
        .finalize();
    let ikm = Zeroizing::new([&xs[..], ks].concat());
    derive(&ikm, &[b"frozen-ai channel v1", &bind[..]])
}
pub fn derive(ikm: &[u8], info: &[&[u8]]) -> Key {
    let mut out = Zeroizing::new([0; 32]);
    Hkdf::<Sha256>::new(None, ikm)
        .expand_multi_info(info, &mut out[..])
        .expect("32 bytes");
    out
}
pub fn encrypt(key: &Key, nonce: &[u8; 12], aad: &[u8], msg: &[u8]) -> Vec<u8> {
    Aes256Gcm::new((&**key).into())
        .encrypt(nonce.into(), Payload { msg, aad })
        .expect("small message")
}
pub fn decrypt(key: &Key, nonce: &[u8; 12], aad: &[u8], msg: &[u8]) -> R<Vec<u8>> {
    Aes256Gcm::new((&**key).into())
        .decrypt(nonce.into(), Payload { msg, aad })
        .map_err(|_| "could not unlock: wrong key, or the data was changed".into())
}
fn key_id(key: &Key) -> [u8; 4] {
    let d = Sha256::new()
        .chain_update(b"frozen-ai key id")
        .chain_update(&key[..])
        .finalize();
    d[..4].try_into().unwrap()
}
/// FZ1 box under a paired channel key.
pub fn seal(key: &Key, plain: &[u8]) -> Vec<u8> {
    let nonce = random::<12>();
    let head = [b"FZ1\x02", &key_id(key)[..], &nonce].concat();
    let body = encrypt(key, &nonce, &head, plain);
    [head, body].concat()
}
pub fn open(key: &Key, blob: &[u8]) -> R<Vec<u8>> {
    if blob.len() < 36 || &blob[..4] != b"FZ1\x02" || !same(&blob[4..8], &key_id(key)) {
        return Err("not a FroZen box for this channel".into());
    }
    decrypt(
        key,
        blob[8..20].try_into().unwrap(),
        &blob[..20],
        &blob[20..],
    )
}
fn stretch(pass: &str, salt: &[u8], log2: u8) -> R<Key> {
    let mut out = Zeroizing::new([0; 32]);
    let p = scrypt::Params::new(log2, 8, 1, 32).map_err(|_| "bad scrypt cost")?;
    scrypt::scrypt(pass.as_bytes(), salt, &p, &mut out[..]).map_err(|_| "scrypt")?;
    Ok(out)
}
/// FZ1 box under a passphrase (scrypt).
pub fn seal_pass(pass: &str, plain: &[u8]) -> R<Vec<u8>> {
    let (salt, nonce) = (random::<16>(), random::<12>());
    let head = [&[b'F', b'Z', b'1', 1, SCRYPT_LOG2][..], &salt, &nonce].concat();
    let body = encrypt(&stretch(pass, &salt, SCRYPT_LOG2)?, &nonce, &head, plain);
    Ok([head, body].concat())
}
pub fn open_pass(pass: &str, blob: &[u8]) -> R<Zeroizing<Vec<u8>>> {
    if blob.len() < 49 || &blob[..4] != b"FZ1\x01" || !(10..=20).contains(&blob[4]) {
        return Err("not a FroZen passphrase box".into());
    }
    let key = stretch(pass, &blob[5..21], blob[4])?;
    decrypt(
        &key,
        blob[21..33].try_into().unwrap(),
        &blob[..33],
        &blob[33..],
    )
    .map(Zeroizing::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pairing_and_tampering() {
        let id = Identity::generate();
        let (k, kx) = join(id.public()).unwrap();
        assert_eq!(*id.accept(&kx).unwrap(), *k);
        assert_ne!(*Identity::generate().accept(&kx).unwrap(), *k);
        let mut b = seal(&k, b"hello");
        assert_eq!(open(&k, &b).unwrap(), b"hello");
        for i in 0..b.len() {
            b[i] ^= 1;
            assert!(open(&k, &b).is_err());
            b[i] ^= 1;
        }
        let mut p = seal_pass("correct horse", b"hello").unwrap();
        assert_eq!(open_pass("correct horse", &p).unwrap()[..], b"hello"[..]);
        assert!(open_pass("wrong horse", &p).is_err());
        *p.last_mut().unwrap() ^= 1;
        assert!(open_pass("correct horse", &p).is_err());
    }
    /// Made by Frozen AI's own seal.py: identity, handshake, channel key, one
    /// channel box and one passphrase box, each holding the tokens "Froz", "en".
    #[test]
    fn opens_what_frozen_ai_sealed() {
        let v: Vec<Vec<u8>> = include_str!("../tests/frozen-ai-seal.hex")
            .lines()
            .map(|l| hex::decode(l).unwrap())
            .collect();
        let id = Identity::from_bytes(v[0][..].try_into().unwrap());
        assert_eq!(id.public(), v[1]);
        let k = id.accept(&v[2]).unwrap();
        assert_eq!(k[..], v[3]);
        assert_eq!(open(&k, &v[4]).unwrap(), b"\x04Froz\x02en");
        assert_eq!(
            open_pass("frozen test", &v[5]).unwrap()[..],
            b"\x04Froz\x02en"[..]
        );
    }
}
