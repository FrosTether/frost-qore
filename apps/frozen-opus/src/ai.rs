//! Private AI jobs.
//!
//! The asker's device scrubs the prompt, seals it to one worker with a FroZen
//! pairing, and hands it to a relay. The relay sees who is asking but not what.
//! The worker sees the scrubbed prompt but not who asked. If the relay and the
//! worker work together, that split is gone.
use crate::{
    hash,
    ledger::Tx,
    now, random,
    seal::{self, Identity, Key},
    Hash, R,
};
use borsh::{BorshDeserialize, BorshSerialize};
use std::{
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

pub const OFFER_TTL: u64 = 600;
pub const MAX_PROMPT: usize = 32 * 1024;
const MAX_ANSWER: usize = 256 * 1024;
const ROTATE: u64 = 3600;

/// A worker's signed offer. The signing key is ML-DSA-87; the pairing key changes every hour.
#[derive(Clone, Debug, BorshSerialize, BorshDeserialize)]
pub struct Offer {
    pub signer: Vec<u8>,
    pub pairing: Vec<u8>,
    pub model: String,
    pub price: u64,
    pub pay_to: Hash,
    pub time: u64,
    pub sig: Vec<u8>,
}
impl Offer {
    /// Stays the same while the pairing key rotates.
    pub fn worker(&self) -> Hash {
        hash(&[b"FROZEN-OPUS/WORKER/1", &self.signer])
    }
    fn digest(&self) -> Hash {
        let bare = Self {
            sig: vec![],
            ..self.clone()
        };
        hash(&[
            b"FROZEN-OPUS/OFFER/1",
            &crate::ledger::network(),
            &borsh::to_vec(&bare).unwrap(),
        ])
    }
    pub fn check(&self) -> R<()> {
        if self.time > now() + 120 || self.time + OFFER_TTL < now() {
            return Err("expired offer".into());
        }
        if self.model.is_empty()
            || self.model.len() > 100
            || self.model.chars().any(char::is_control)
            || self.pairing.len() != seal::PUB
        {
            return Err("malformed offer".into());
        }
        Ok(qoin_crypto::check(
            qoin_crypto::ML,
            &self.signer,
            &self.digest(),
            &self.sig,
        )?)
    }
}

#[derive(BorshSerialize, BorshDeserialize)]
struct Request {
    prompt: String,
    payment: Option<Tx>,
}
#[derive(BorshSerialize, BorshDeserialize)]
enum Reply {
    Done {
        answer: String,
        model: String,
        sig: Vec<u8>,
    },
    Failed(String),
}
fn receipt(job: &[u8], answer: &str, model: &str) -> Hash {
    hash(&[
        b"FROZEN-OPUS/RECEIPT/1",
        &hash(&[job]),
        &hash(&[answer.as_bytes()]),
        model.as_bytes(),
    ])
}
/// Pad to a power of two, at least 2 KiB, so size says little about content.
fn pad(plain: Vec<u8>) -> Vec<u8> {
    let mut b = (plain.len() as u32).to_be_bytes().to_vec();
    b.extend(plain);
    b.resize(b.len().next_power_of_two().max(2048), 0);
    b
}
fn unpad(b: &[u8]) -> R<&[u8]> {
    let n = b.get(..4).ok_or("short job")?;
    Ok(
        b.get(4..4 + u32::from_be_bytes(n.try_into().unwrap()) as usize)
            .ok_or("short job")?,
    )
}
/// Separate keys each way, so a relay can't bounce a request back as an answer.
fn ways(k: &Key) -> (Key, Key) {
    (
        seal::derive(&k[..], &[b"frozen-opus ask"]),
        seal::derive(&k[..], &[b"frozen-opus answer"]),
    )
}

/// Seal a job. Returns the bytes for the relay and the state needed to open the answer.
pub struct Pending {
    pub blob: Vec<u8>,
    answer: Key,
    offer: Offer,
}
pub fn ask(offer: &Offer, prompt: &str, payment: Option<Tx>) -> R<Pending> {
    offer.check()?;
    if prompt.len() > MAX_PROMPT {
        return Err("that prompt is too long".into());
    }
    let (k, kx) = seal::join(&offer.pairing)?;
    let (up, answer) = ways(&k);
    let plain = borsh::to_vec(&Request {
        prompt: prompt.into(),
        payment,
    })
    .unwrap();
    Ok(Pending {
        blob: [kx, seal::seal(&up, &pad(plain))].concat(),
        answer,
        offer: offer.clone(),
    })
}
impl Pending {
    pub fn finish(&self, blob: &[u8]) -> R<String> {
        match borsh::from_slice(unpad(&seal::open(&self.answer, blob)?)?)
            .map_err(|_| "malformed answer")?
        {
            Reply::Failed(e) => Err(format!("the AI node refused: {e}")),
            Reply::Done { answer, model, sig } => {
                if model != self.offer.model {
                    return Err("the AI node answered with another model".into());
                }
                qoin_crypto::check(
                    qoin_crypto::ML,
                    &self.offer.signer,
                    &receipt(&self.blob, &answer, &model),
                    &sig,
                )?;
                Ok(answer)
            }
        }
    }
}

/// Where a worker gets its answers.
#[derive(Clone)]
pub enum Brain {
    /// For tests: repeats the prompt.
    Echo,
    /// An OpenAI-compatible server on this machine (Ollama, llama.cpp, Frozen AI).
    Local { host: String, model: String },
}
impl Brain {
    pub fn local(url: &str, model: &str) -> R<Self> {
        let host = url
            .strip_prefix("http://")
            .ok_or("the AI server must be http:// on this machine")?
            .trim_end_matches('/');
        let ok = host
            .to_socket_addrs()
            .map_err(|e| format!("{host}: {e}"))?
            .all(|a| a.ip().is_loopback());
        if !ok || host.contains('/') {
            return Err(
                "the AI server must run on this machine, like http://127.0.0.1:11434".into(),
            );
        }
        Ok(Self::Local {
            host: host.into(),
            model: model.into(),
        })
    }
    pub fn answer(&self, prompt: &str) -> R<String> {
        let Self::Local { host, model } = self else {
            return Ok(format!("You said: {prompt}"));
        };
        let body = serde_json::json!({
            "model": model, "stream": false, "max_tokens": 1024,
            "messages": [{"role": "user", "content": prompt}],
        })
        .to_string();
        let go = || -> std::io::Result<Vec<u8>> {
            let mut s = TcpStream::connect(host)?;
            s.set_read_timeout(Some(Duration::from_secs(300)))?;
            // HTTP/1.0: the reply ends when the connection does.
            write!(s, "POST /v1/chat/completions HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
            let mut v = vec![];
            s.take(4 << 20).read_to_end(&mut v)?;
            Ok(v)
        };
        let raw = go().map_err(|e| format!("the local AI server didn't answer: {e}"))?;
        let at = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("bad reply from the local AI server")?;
        let status = String::from_utf8_lossy(&raw[..at])
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        if status.split(' ').nth(1) != Some("200") {
            return Err(format!("the local AI server said: {status}"));
        }
        let v: serde_json::Value = serde_json::from_slice(&raw[at + 4..])
            .map_err(|_| "bad reply from the local AI server")?;
        let text = v["choices"][0]["message"]["content"]
            .as_str()
            .ok_or("the local AI server gave no text")?;
        if text.len() > MAX_ANSWER {
            return Err("the answer was too long".into());
        }
        Ok(text.trim().into())
    }
}

/// A node's AI side.
pub struct Worker {
    pub brain: Brain,
    pub model: String,
    pub price: u64,
    pub pay_to: Hash,
    signer: qoin_crypto::Secret,
    keys: Vec<(u64, Identity)>, // newest last
    seen: std::collections::HashSet<Hash>,
}
/// A job that has been opened but not answered.
pub struct Job {
    pub prompt: String,
    pub payment: Option<Tx>,
    answer: Key,
    digest_of: Vec<u8>,
}
impl Worker {
    pub fn new(
        brain: Brain,
        model: String,
        price: u64,
        pay_to: Hash,
        signer: qoin_crypto::Secret,
    ) -> Self {
        Self {
            brain,
            model,
            price,
            pay_to,
            signer,
            keys: vec![],
            seen: Default::default(),
        }
    }
    /// A fresh signed offer. Rotates the pairing key when it is an hour old.
    pub fn offer(&mut self) -> R<Offer> {
        if self.keys.last().is_none_or(|k| k.0 + ROTATE <= now()) {
            self.keys.push((now(), Identity::generate()));
            if self.keys.len() > 2 {
                self.keys.remove(0); // jobs sealed to it can't be opened any more
            }
        }
        let mut o = Offer {
            signer: qoin_crypto::public(qoin_crypto::ML, &self.signer)?,
            pairing: self.keys.last().unwrap().1.public().to_vec(),
            model: self.model.clone(),
            price: self.price,
            pay_to: self.pay_to,
            time: now(),
            sig: vec![],
        };
        o.sig = qoin_crypto::sign(qoin_crypto::ML, &self.signer, &o.digest())?;
        Ok(o)
    }
    pub fn open(&mut self, blob: &[u8]) -> R<Job> {
        let (kx, sealed) = blob.split_at_checked(seal::KX).ok_or("short job")?;
        for (_, id) in self.keys.iter().rev() {
            let Ok(k) = id.accept(kx) else { continue };
            let (up, answer) = ways(&k);
            let Ok(plain) = seal::open(&up, sealed) else {
                continue;
            };
            if !self.seen.insert(hash(&[kx])) {
                return Err("this job was already sent".into());
            }
            let r: Request = borsh::from_slice(unpad(&plain)?).map_err(|_| "malformed job")?;
            if r.prompt.len() > MAX_PROMPT {
                return Err("prompt too long".into());
            }
            return Ok(Job {
                prompt: r.prompt,
                payment: r.payment,
                answer,
                digest_of: blob.to_vec(),
            });
        }
        Err("this job isn't for our current keys".into())
    }
    /// What a payment must do before we work: send at least the price to our lock.
    pub fn paid(&self, tx: Option<&Tx>) -> R<()> {
        let got: u64 = tx.map_or(0, |t| {
            t.body
                .to
                .iter()
                .filter(|o| o.lock == self.pay_to)
                .fold(0, |a, o| a.saturating_add(o.atoms))
        });
        if got < self.price {
            Err(format!(
                "the price is {} atoms, the payment was {got}",
                self.price
            ))
        } else {
            Ok(())
        }
    }
    pub fn signer(&self) -> qoin_crypto::Secret {
        self.signer.clone()
    }
}
impl Job {
    /// Seal the result for the asker.
    pub fn reply(&self, result: R<String>, model: &str, signer: &[u8]) -> Vec<u8> {
        let done = result.and_then(|answer| {
            let sig = qoin_crypto::sign(
                qoin_crypto::ML,
                signer,
                &receipt(&self.digest_of, &answer, model),
            )?;
            Ok(Reply::Done {
                answer,
                model: model.into(),
                sig,
            })
        });
        let r = done.unwrap_or_else(Reply::Failed);
        seal::seal(&self.answer, &pad(borsh::to_vec(&r).unwrap()))
    }
}
pub fn job_id() -> u64 {
    u64::from_be_bytes(random())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn worker() -> Worker {
        Worker::new(
            Brain::Echo,
            "echo".into(),
            0,
            [1; 32],
            qoin_crypto::create(qoin_crypto::ML).unwrap(),
        )
    }
    #[test]
    fn sealed_round_trip_and_forgery() {
        let mut w = worker();
        let offer = w.offer().unwrap();
        let p = ask(&offer, "the prompt", None).unwrap();
        assert!(!p.blob.windows(6).any(|x| x == b"prompt"));
        assert_eq!(
            p.blob.len(),
            ask(&offer, &"y".repeat(1500), None).unwrap().blob.len(),
            "similar sizes look alike"
        );
        let job = w.open(&p.blob).unwrap();
        assert_eq!(job.prompt, "the prompt");
        assert!(w.open(&p.blob).is_err(), "a relay can't run a job twice");
        let r = job.reply(Ok("answer".into()), "echo", &w.signer());
        assert_eq!(p.finish(&r).unwrap(), "answer");
        assert!(
            p.finish(&p.blob[seal::KX..]).is_err(),
            "a bounced request is not an answer"
        );
        let other = qoin_crypto::create(qoin_crypto::ML).unwrap();
        assert!(p
            .finish(&job.reply(Ok("fake".into()), "echo", &other))
            .is_err());
        assert!(p
            .finish(&job.reply(Ok("x".into()), "cheaper-model", &w.signer()))
            .is_err());
        assert!(worker().open(&p.blob).is_err());
        assert!(p
            .finish(&job.reply(Err("busy".into()), "echo", &w.signer()))
            .unwrap_err()
            .contains("busy"));
    }
    #[test]
    fn offers_are_signed_and_expire() {
        let offer = worker().offer().unwrap();
        offer.check().unwrap();
        assert!(Offer {
            price: 1,
            ..offer.clone()
        }
        .check()
        .is_err());
        assert!(Offer {
            pay_to: [2; 32],
            ..offer.clone()
        }
        .check()
        .is_err());
        assert!(Offer {
            time: offer.time - OFFER_TTL - 1,
            ..offer
        }
        .check()
        .is_err());
        assert!(Brain::local("http://93.184.216.34:80", "m").is_err());
        assert!(Brain::local("https://127.0.0.1:1", "m").is_err());
        assert!(Brain::local("http://127.0.0.1:11434", "m").is_ok());
    }
}
