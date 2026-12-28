//! Private AI jobs.
//!
//! The asker's device scrubs the prompt, seals it to one worker with a FroZen
//! pairing, and hands it to a relay. The relay sees who is asking but not what.
//! The worker sees the scrubbed prompt but not who asked. If the relay and the
//! worker work together, that split is gone.
//!
//! Every job has its own keys. The worker makes a pairing key for one job,
//! signs it, and destroys it when the job opens; the asker's side never leaves
//! memory. So a recorded job stays sealed even if every lasting key is stolen
//! later.
use crate::{
    hash,
    ledger::Tx,
    now, random,
    seal::{self, Identity, Key},
    Hash, R,
};
use borsh::{BorshDeserialize, BorshSerialize};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

pub const OFFER_TTL: u64 = 600;
pub const MAX_PROMPT: usize = 32 * 1024;
const MAX_ANSWER: usize = 256 * 1024;
/// How long an unused job key lives.
const KEY_TTL: u64 = 120;
const MAX_KEYS: usize = 1024;
const KEY_ID: usize = 16;

/// A worker's signed offer. The signing key is ML-DSA-87.
#[derive(Clone, Debug, BorshSerialize, BorshDeserialize)]
pub struct Offer {
    pub signer: Vec<u8>,
    pub model: String,
    /// Tenths of a token per second, measured by the node itself. 0 is unknown.
    pub speed: u32,
    pub price: u64,
    pub pay_to: Hash,
    pub time: u64,
    pub sig: Vec<u8>,
}
impl Offer {
    pub fn worker(&self) -> Hash {
        crate::identity(&self.signer)
    }
    fn digest(&self) -> Hash {
        let bare = Self {
            sig: vec![],
            ..self.clone()
        };
        hash(&[
            b"FROZEN-OPUS/OFFER/2",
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

/// A pairing key for one job, signed by the worker.
#[derive(Clone, Debug, BorshSerialize, BorshDeserialize)]
pub struct JobKey {
    pub pairing: Vec<u8>,
    pub time: u64,
    pub sig: Vec<u8>,
}
impl JobKey {
    fn digest(&self) -> Hash {
        hash(&[
            b"FROZEN-OPUS/JOB-KEY/1",
            &crate::ledger::network(),
            &self.time.to_le_bytes(),
            &self.pairing,
        ])
    }
    fn check(&self, signer: &[u8]) -> R<()> {
        if self.pairing.len() != seal::PUB || self.time > now() + 120 || self.time + 300 < now() {
            return Err("malformed or old job key".into());
        }
        qoin_crypto::check(qoin_crypto::ML, signer, &self.digest(), &self.sig)
            .map_err(|_| "this job key isn't from that AI node".into())
    }
}
fn key_id(pairing: &[u8]) -> [u8; KEY_ID] {
    hash(&[b"FROZEN-OPUS/JOB-KEY-ID/1", pairing])[..KEY_ID]
        .try_into()
        .unwrap()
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
/// What goes on the chain. Only the asker and the worker know the job's answer
/// key, so nobody else can test a guess at the prompt or answer against it.
fn receipt(key: &Key, job: &[u8], answer: &str, model: &str) -> Hash {
    hash(&[
        b"FROZEN-OPUS/RECEIPT/2",
        &hash(&[b"FROZEN-OPUS/RECEIPT-SALT/1", &key[..]]),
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
pub fn ask(offer: &Offer, key: &JobKey, prompt: &str, payment: Option<Tx>) -> R<Pending> {
    offer.check()?;
    key.check(&offer.signer)?;
    if prompt.len() > MAX_PROMPT {
        return Err("that prompt is too long".into());
    }
    let (k, kx) = seal::join(&key.pairing)?;
    let (up, answer) = ways(&k);
    let plain = borsh::to_vec(&Request {
        prompt: prompt.into(),
        payment,
    })
    .unwrap();
    Ok(Pending {
        blob: [
            &key_id(&key.pairing)[..],
            &kx,
            &seal::seal(&up, &pad(plain)),
        ]
        .concat(),
        answer,
        offer: offer.clone(),
    })
}
impl Pending {
    /// The answer, and the receipt that the worker puts on the chain.
    pub fn finish(&self, blob: &[u8]) -> R<(String, Hash)> {
        match borsh::from_slice(unpad(&seal::open(&self.answer, blob)?)?)
            .map_err(|_| "malformed answer")?
        {
            Reply::Failed(e) => Err(format!("the AI node refused: {e}")),
            Reply::Done { answer, model, sig } => {
                if model != self.offer.model {
                    return Err("the AI node answered with another model".into());
                }
                let receipt = receipt(&self.answer, &self.blob, &answer, &model);
                qoin_crypto::check(qoin_crypto::ML, &self.offer.signer, &receipt, &sig)?;
                Ok((answer, receipt))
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
        Ok(self.timed(prompt, 1024)?.0)
    }
    /// The answer, how many tokens it took and how long.
    fn timed(&self, prompt: &str, max: u32) -> R<(String, u64, Duration)> {
        let Self::Local { host, model } = self else {
            return Ok((format!("You said: {prompt}"), 0, Duration::ZERO));
        };
        let body = serde_json::json!({
            "model": model, "stream": false, "max_tokens": max,
            "messages": [{"role": "user", "content": prompt}],
        })
        .to_string();
        let start = Instant::now();
        let v = http(host, "POST /v1/chat/completions", &body)?;
        let took = start.elapsed();
        let text = v["choices"][0]["message"]["content"]
            .as_str()
            .ok_or("the local AI server gave no text")?;
        if text.len() > MAX_ANSWER {
            return Err("the answer was too long".into());
        }
        let tokens = v["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        Ok((text.trim().into(), tokens, took))
    }
    /// Tokens per second on this device, from a short real answer. The first
    /// call loads the model and isn't counted.
    pub fn speed(&self) -> R<f64> {
        const TRY: &str = "Count from one to fifty in words.";
        if matches!(self, Self::Echo) {
            return Err("echo isn't a model".into());
        }
        self.timed(TRY, 1)?;
        let (_, tokens, took) = self.timed(TRY, 48)?;
        if tokens == 0 {
            return Err("the local AI server doesn't count tokens".into());
        }
        Ok(tokens as f64 / took.as_secs_f64().max(1e-3))
    }
    /// The models a local server can run.
    pub fn models(url: &str) -> R<Vec<String>> {
        let Self::Local { host, .. } = Self::local(url, "")? else {
            unreachable!()
        };
        let v = http(&host, "GET /v1/models", "")?;
        let list = v["data"]
            .as_array()
            .ok_or("the local AI server listed no models")?;
        Ok(list
            .iter()
            .filter_map(|m| Some(m["id"].as_str()?.to_string()))
            .collect())
    }
}
/// One request to the AI server on this machine.
fn http(host: &str, what: &str, body: &str) -> R<serde_json::Value> {
    let go = || -> std::io::Result<Vec<u8>> {
        let mut s = TcpStream::connect(host)?;
        s.set_read_timeout(Some(Duration::from_secs(300)))?;
        // HTTP/1.0: the reply ends when the connection does.
        write!(s, "{what} HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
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
    serde_json::from_slice(&raw[at + 4..]).map_err(|_| "bad reply from the local AI server".into())
}

/// A node's AI side.
pub struct Worker {
    pub brain: Brain,
    pub model: String,
    pub price: u64,
    pub pay_to: Hash,
    /// Tenths of a token per second.
    pub speed: u32,
    signer: qoin_crypto::Secret,
    /// One for each job that was asked for and hasn't arrived.
    keys: HashMap<[u8; KEY_ID], (u64, Identity)>,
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
            speed: 0,
            signer,
            keys: HashMap::new(),
        }
    }
    /// A fresh signed offer.
    pub fn offer(&self) -> R<Offer> {
        let mut o = Offer {
            signer: qoin_crypto::public(qoin_crypto::ML, &self.signer)?,
            model: self.model.clone(),
            speed: self.speed,
            price: self.price,
            pay_to: self.pay_to,
            time: now(),
            sig: vec![],
        };
        o.sig = qoin_crypto::sign(qoin_crypto::ML, &self.signer, &o.digest())?;
        Ok(o)
    }
    /// A new pairing key for one job.
    pub fn job_key(&mut self) -> R<JobKey> {
        self.keys.retain(|_, k| k.0 + KEY_TTL >= now());
        if self.keys.len() >= MAX_KEYS {
            return Err("busy, try again later".into());
        }
        let id = Identity::generate();
        let mut k = JobKey {
            pairing: id.public().to_vec(),
            time: now(),
            sig: vec![],
        };
        k.sig = qoin_crypto::sign(qoin_crypto::ML, &self.signer, &k.digest())?;
        self.keys.insert(key_id(&k.pairing), (k.time, id));
        Ok(k)
    }
    /// Open a job and destroy its pairing key, so nothing can open it again.
    pub fn open(&mut self, blob: &[u8]) -> R<Job> {
        let (name, rest) = blob.split_at_checked(KEY_ID).ok_or("short job")?;
        let (kx, sealed) = rest.split_at_checked(seal::KX).ok_or("short job")?;
        let name: [u8; KEY_ID] = name.try_into().unwrap();
        let (_, id) = self
            .keys
            .get(&name)
            .ok_or("this job's key was used, is too old, or isn't ours")?;
        let (up, answer) = ways(&id.accept(kx)?);
        let plain = zeroize::Zeroizing::new(seal::open(&up, sealed)?);
        self.keys.remove(&name);
        let r: Request = borsh::from_slice(unpad(&plain)?).map_err(|_| "malformed job")?;
        if r.prompt.len() > MAX_PROMPT {
            return Err("prompt too long".into());
        }
        Ok(Job {
            prompt: r.prompt,
            payment: r.payment,
            answer,
            digest_of: blob.to_vec(),
        })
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
    /// Seal the result for the asker. Also returns the receipt, if there is an answer.
    pub fn reply(&self, result: R<String>, model: &str, signer: &[u8]) -> (Vec<u8>, Option<Hash>) {
        let done = result.and_then(|answer| {
            let receipt = receipt(&self.answer, &self.digest_of, &answer, model);
            let sig = qoin_crypto::sign(qoin_crypto::ML, signer, &receipt)?;
            let model = model.into();
            Ok((Reply::Done { answer, model, sig }, Some(receipt)))
        });
        let (r, receipt) = done.unwrap_or_else(|e| (Reply::Failed(e), None));
        let blob = seal::seal(&self.answer, &pad(borsh::to_vec(&r).unwrap()));
        (blob, receipt)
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
        let key = w.job_key().unwrap();
        let p = ask(&offer, &key, "the prompt", None).unwrap();
        assert!(!p.blob.windows(6).any(|x| x == b"prompt"));
        assert_eq!(
            p.blob.len(),
            ask(&offer, &key, &"y".repeat(1500), None)
                .unwrap()
                .blob
                .len(),
            "similar sizes look alike"
        );
        let mut broken = p.blob.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(w.open(&broken).is_err());
        let job = w.open(&p.blob).unwrap();
        assert_eq!(job.prompt, "the prompt");
        let (r, receipt) = job.reply(Ok("answer".into()), "echo", &w.signer());
        assert_eq!(p.finish(&r).unwrap(), ("answer".into(), receipt.unwrap()));
        assert!(
            p.finish(&p.blob[KEY_ID + seal::KX..]).is_err(),
            "a bounced request is not an answer"
        );
        let other = qoin_crypto::create(qoin_crypto::ML).unwrap();
        assert!(p
            .finish(&job.reply(Ok("fake".into()), "echo", &other).0)
            .is_err());
        assert!(p
            .finish(&job.reply(Ok("x".into()), "cheaper-model", &w.signer()).0)
            .is_err());
        let (r, receipt) = job.reply(Err("busy".into()), "echo", &w.signer());
        assert!(p.finish(&r).unwrap_err().contains("busy") && receipt.is_none());
    }
    #[test]
    fn every_job_has_its_own_key_and_it_is_destroyed() {
        let mut w = worker();
        let offer = w.offer().unwrap();
        let (one, two) = (w.job_key().unwrap(), w.job_key().unwrap());
        assert_ne!(one.pairing, two.pairing);
        let p = ask(&offer, &one, "first", None).unwrap();
        w.open(&p.blob).unwrap();
        assert_eq!(w.keys.len(), 1, "only the unused key is left");
        // Whoever takes the whole node now still can't open the recorded job.
        assert!(w.open(&p.blob).is_err());
        assert!(w
            .keys
            .values()
            .all(|(_, id)| id
                .accept(&p.blob[KEY_ID..][..seal::KX])
                .map_or(true, |k| seal::open(
                    &ways(&k).0,
                    &p.blob[KEY_ID + seal::KX..]
                )
                .is_err())));
        // A relay can't slip in a key of its own.
        let fake = worker().job_key().unwrap();
        assert!(ask(&offer, &fake, "x", None).is_err());
        w.keys.values_mut().for_each(|k| k.0 -= KEY_TTL + 1);
        w.job_key().unwrap();
        assert_eq!(w.keys.len(), 1, "unused keys expire");
    }
    /// A stand-in for Ollama or llama-server.
    #[test]
    fn measures_a_local_model() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let (mut b, mut part) = (vec![], [0; 4096]);
                while !b.ends_with(b"}") && !(b.starts_with(b"GET") && b.ends_with(b"\r\n\r\n")) {
                    let n = s.read(&mut part).unwrap();
                    b.extend_from_slice(&part[..n]);
                }
                let long = String::from_utf8_lossy(&b).contains("\"max_tokens\":48");
                let body = if b.starts_with(b"GET") {
                    r#"{"data":[{"id":"qwen3.5:2b"}]}"#.to_string()
                } else {
                    std::thread::sleep(Duration::from_millis(if long { 480 } else { 0 }));
                    r#"{"choices":[{"message":{"content":"one"}}],"usage":{"completion_tokens":48}}"#.to_string()
                };
                write!(s, "HTTP/1.0 200 OK\r\n\r\n{body}").unwrap();
            }
        });
        assert_eq!(Brain::models(&url).unwrap(), ["qwen3.5:2b"]);
        let speed = Brain::local(&url, "qwen3.5:2b").unwrap().speed().unwrap();
        assert!((20.0..=100.0).contains(&speed), "{speed}");
        assert!(Brain::Echo.speed().is_err());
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
