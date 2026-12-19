//! Offline self-attestation. Only an identity key can sign, never a wallet file.
use qoin_crypto::{check, public, sign, ML};
use qoin_primitives::hash;
use qoin_wallet::{identity, new_identity, password, save};
use std::{env, fs, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = a.iter().map(String::as_str).collect();
    let message = |file: &str| -> Result<_, Box<dyn std::error::Error>> {
        if fs::metadata(file)?.len() > 8192 {
            return Err("metadata limit".into());
        }
        Ok(hash(&[b"QOIN_TRACK_ASSOCIATION_V2", &fs::read(file)?]))
    };
    match args.as_slice() {
        ["new", path] => println!(
            "{}",
            hex::encode(new_identity(Path::new(path), password()?.as_bytes())?)
        ),
        ["sign", path, file, out] => {
            let sk = identity(Path::new(path), password()?.as_bytes())?;
            let pk = public(ML, &sk)?;
            let sig = sign(ML, &sk, &message(file)?)?;
            save(Path::new(out), &[pk, sig].concat())?;
        }
        ["verify", expected, file, sig] => {
            let data = fs::read(sig)?;
            if data.len() != 5261 {
                return Err("invalid association length".into());
            }
            let (pk, sig) = data.split_at(1952);
            if hex::encode(qoin_crypto::lock(ML, pk)?) != *expected {
                return Err("wrong identity".into());
            }
            check(ML, pk, &message(file)?, sig)?;
            println!("Identity signature valid. Account ownership requires separate verification.");
        }
        _ => return Err("qoin-identity new KEY | sign KEY JSON SIG | verify ID JSON SIG".into()),
    }
    Ok(())
}
