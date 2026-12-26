//! Suite adapters. ML-DSA-87 (FIPS 204, category 5) is the active spending suite.
//! ML-DSA-65 stays as a legacy adapter only; consensus no longer accepts it.
use sha3::{Digest, Sha3_256};
use zeroize::Zeroizing;
pub type Secret = Zeroizing<Vec<u8>>;
/// Active suite: ML-DSA-87.
pub const ML: u16 = 0x0104;
/// Legacy ML-DSA-65 (retired from consensus).
pub const ML65: u16 = 0x0101;
pub const SLH128: u16 = 0x0102;
pub const SLH192: u16 = 0x0103;
const CTX: &[u8] = b"WAVENOTE_SPEND_V2";
type R<T> = Result<T, &'static str>;
pub fn lock(suite: u16, pk: &[u8]) -> R<[u8; 32]> {
    if !matches!((suite, pk.len()), (ML, 2592) | (ML65, 1952) | (SLH128, 32) | (SLH192, 48)) {
        return Err("unsupported suite or public key");
    }
    let mut h = Sha3_256::new();
    h.update(b"QOIN_LOCK_V2");
    h.update(suite.to_be_bytes());
    h.update(pk);
    Ok(h.finalize().into())
}
macro_rules! adapter{
 ($name:ident,$lib:ident,$module:ident $(,$hedged:literal)?)=>{
 mod $name{
 use super::*;
 use $lib::{traits::*, $module as suite};
 pub fn create()->R<Secret>{
 let (_,sk)=suite::try_keygen()?;
 let bytes=Zeroizing::new(sk.into_bytes());
 Ok(Zeroizing::new(bytes.to_vec()))
 }
 fn read(bytes:&[u8])->R<suite::PrivateKey>{suite::PrivateKey::try_from_bytes(bytes.try_into().map_err(|_|"private length")?)}
 pub fn public(bytes:&[u8])->R<Vec<u8>>{Ok(read(bytes)?.get_public_key().into_bytes().to_vec())}
 pub fn sign(bytes:&[u8],msg:&[u8])->R<Vec<u8>>{Ok(read(bytes)?.try_sign(msg,CTX $(,$hedged)?)?.to_vec())}
 pub fn check(pk:&[u8],msg:&[u8],sig:&[u8])->R<()>{
 let key=suite::PublicKey::try_from_bytes(pk.try_into().map_err(|_|"public length")?)?;
 if !key.verify(msg,sig.try_into().map_err(|_|"signature length")?,CTX){return Err("invalid signature")}
 Ok(())
 }
 }
 }
}
adapter!(ml, fips204, ml_dsa_87);
adapter!(ml65, fips204, ml_dsa_65);
adapter!(s128, fips205, slh_dsa_shake_128s, true);
adapter!(s192, fips205, slh_dsa_shake_192s, true);
macro_rules! dispatch{
 ($name:ident($($a:ident:$ty:ty),*) -> $r:ty)=>{
 pub fn $name(suite:u16,$($a:$ty),*) ->R<$r>{
 match suite{ML=>ml::$name($($a),*),ML65=>ml65::$name($($a),*),SLH128=>s128::$name($($a),*),SLH192=>s192::$name($($a),*),_=>Err("suite disabled")}
 }
 }
}
dispatch!(create()->Secret);
dispatch!(public(sk:&[u8])->Vec<u8>);
dispatch!(sign(sk:&[u8],msg:&[u8])->Vec<u8>);
dispatch!(check(pk:&[u8],msg:&[u8],sig:&[u8])->());
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures() {
        for s in [ML, ML65, SLH128, SLH192] {
            let sk = create(s).unwrap();
            let pk = public(s, &sk).unwrap();
            let sig = sign(s, &sk, b"QDEV").unwrap();
            check(s, &pk, b"QDEV", &sig).unwrap();
            assert!(check(s, &pk, b"QTST", &sig).is_err());
            assert!(check(s, &pk, b"QDEV", &sig[1..]).is_err());
        }
        assert!(create(0x301).is_err());
        let sk = create(ML).unwrap();
        assert_eq!((sk.len(), public(ML, &sk).unwrap().len()), (4896, 2592));
        assert_eq!(sign(ML, &sk, b"x").unwrap().len(), 4627);
    }
}
