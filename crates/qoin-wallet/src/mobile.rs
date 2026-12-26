//! In-memory Qoin.me codec. Only ciphertext and public data cross the FFI boundary.
use super::*;
use qoin_crypto::{check, sign};
use qoin_primitives::hash;
use std::{panic::{catch_unwind, AssertUnwindSafe}, slice};

const PREFIX: &[u8] = b"QMEQNA03\x00\x00\x05\x39\x01\x04\x13\x01\x00\x01\x00\x00\x00\x00\x00\x03";
const KEYS: usize = 5; // payout, next receive, change, birth, voice
const SK: usize = 4896;
const PK: usize = 2592;
const SIG: usize = 4627;
const HEADER: usize = 24 + 16 + 24;
const BODY: usize = KEYS * SK + 32 + 2 * SIG;
const FILE: usize = HEADER + BODY + 16;
const INFO: usize = 32 * (KEYS + 1);
const LABEL: &[u8] = b"voluntaryistj.qoin.me";

fn random(dst: &mut [u8]) -> R<()> {
    OsRng.try_fill_bytes(dst).map_err(|_| "entropy")
}

fn attest(body: &mut [u8], issue: bool) -> R<[u8; INFO]> {
    if body.len() != BODY { return Err("length"); }
    let (keys, rest) = body.split_at_mut(KEYS * SK);
    let (salt, signatures) = rest.split_at_mut(32);
    let mut info = [0u8; INFO];
    let mut public_keys = Vec::with_capacity(KEYS);
    for (i, key) in keys.chunks_exact(SK).enumerate() {
        let pk = public(ML, key)?;
        if pk.len() != PK || public_keys.contains(&pk) { return Err("key set"); }
        info[i*32..i*32+32].copy_from_slice(&lock(ML, &pk)?);
        public_keys.push(pk);
    }
    // No chain registration, mining, spend or unrestricted message signing.
    let commitment = hash(&[b"FROSTQOIN_NAME_LOCAL_V1", salt, LABEL]);
    let id = hash(&[b"FROSTQOIN_QNA_LOCAL_V1", PREFIX, &commitment, &info[..KEYS*32]]);
    info[KEYS*32..].copy_from_slice(&id);
    for (n, sig) in signatures.chunks_exact_mut(SIG).enumerate() {
        let index = 3+n;
        let msg = hash(&[b"FROSTQOIN_QNA_ATTEST_LOCAL_V1", &[index as u8], &id]);
        if issue {
            let signature = sign(ML, &keys[index*SK..(index+1)*SK], &msg)?;
            if signature.len() != SIG { return Err("signature length"); }
            sig.copy_from_slice(&signature);
        }
        check(ML, &public_keys[index], &msg, sig)?;
    }
    Ok(info)
}

fn process(mode: u32, pass: &[u8], file: &mut [u8], out: &mut [u8]) -> Result<(), i32> {
    if pass.len()<16 || pass.len()>1024 || out.len()!=INFO { return Err(1); }
    if mode==2 && file.len()==WALLET {
        let sk=decrypt_bytes(file,pass,TAG).map_err(|_| 6)?;
        out[..32].copy_from_slice(&address(&sk).map_err(|_| 7)?);
        return Ok(());
    }
    if mode==2 && file.len()==4096 {
        out[..32].copy_from_slice(&legacy_address(file,pass).map_err(|_| 6)?);
        return Ok(());
    }
    if file.len()!=FILE || mode>1 {return Err(1);}
    let (head,sealed)=file.split_at_mut(HEADER);
    if mode==1 {
        head[..24].copy_from_slice(PREFIX);
        random(&mut head[24..]).map_err(|_|2)?;
    } else if &head[..24]!=PREFIX {return Err(1);}
    let box_key=cipher(pass,&head[24..40]).map_err(|_|3)?;
    let nonce=&head[40..64];
    if mode==1 {
        let mut body=Zeroizing::new(vec![0;BODY]);
        for slot in body[..KEYS*SK].chunks_exact_mut(SK) {
            let secret=create(ML).map_err(|_|4)?;
            if secret.len()!=SK {return Err(4);}
            slot.copy_from_slice(&secret);
        }
        random(&mut body[KEYS*SK..KEYS*SK+32]).map_err(|_|2)?;
        attest(&mut body,true).map_err(|_|7)?;
        let encrypted=box_key.encrypt(nonce.into(),Payload{msg:&body,aad:head}).map_err(|_|5)?;
        sealed.copy_from_slice(&encrypted);
    }
    let mut body=Zeroizing::new(box_key.decrypt(nonce.into(),Payload{msg:sealed,aad:head}).map_err(|_|6)?);
    out.copy_from_slice(&attest(&mut body,false).map_err(|_|7)?);
    Ok(())
}

/// # Safety
/// The caller must supply distinct, live buffers of the indicated lengths.
/// Password is read only. File is written only for mode 1. Info is 192 bytes.
#[no_mangle]
pub unsafe extern "C" fn frost_qore_wallet(mode:u32, p:*const u8, n:usize,
        f:*mut u8, m:usize, info:*mut u8) -> i32 {
    if p.is_null() || f.is_null() || info.is_null() || !(16..=1024).contains(&n)
        || !matches!(m,FILE|WALLET|4096) {return 1;}
    catch_unwind(AssertUnwindSafe(|| {
        let pass=unsafe{slice::from_raw_parts(p,n)};
        let file=unsafe{slice::from_raw_parts_mut(f,m)};
        let out=unsafe{slice::from_raw_parts_mut(info,INFO)};
        out.fill(0);
        process(mode,pass,file,out).err().unwrap_or(0)
    })).unwrap_or(8)
}

#[test]
fn fresh_roundtrip_and_tamper() {
    let mut f=vec![0;FILE];
    let mut out=[0;INFO];
    let mut p=Zeroizing::new([0;32]);
    random(&mut *p).unwrap();
    process(1,&*p,&mut f,&mut out).unwrap();
    let original=out;
    out.fill(0);
    process(0,&*p,&mut f,&mut out).unwrap();
    assert_eq!(out,original);
    assert_ne!(&out[..32],&out[96..128]);
    p[0]^=1;
    assert_eq!(process(0,&*p,&mut f,&mut out),Err(6));
    p[0]^=1;
    f[FILE-1]^=1;
    assert_eq!(process(0,&*p,&mut f,&mut out),Err(6));
    f[0]^=1;
    assert_eq!(process(0,&*p,&mut f,&mut out),Err(1));
}

#[test]
fn identity_rejects_swapped_keys_and_corrupt_signatures() {
    let mut b=Zeroizing::new(vec![0;BODY]);
    for slot in b[..KEYS*SK].chunks_exact_mut(SK) {
        slot.copy_from_slice(&create(ML).unwrap());
    }
    attest(&mut b,true).unwrap();
    for pos in [KEYS*SK,KEYS*SK+32,BODY-1] {
        b[pos]^=1;
        assert!(attest(&mut b,false).is_err());
        b[pos]^=1;
    }
    let (left,right)=b.split_at_mut(4*SK);
    left[3*SK..].swap_with_slice(&mut right[..SK]);
    assert!(attest(&mut b,false).is_err());
}
