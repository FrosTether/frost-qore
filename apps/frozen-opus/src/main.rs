use frozen_opus::{
    ai::{self, Brain, Worker},
    ledger::{LockInfo, Out, Tx, ATOMS},
    link::Endpoint,
    node::{Client, Node},
    pool::{self, View},
    scrub,
    seal::Identity,
    sound, speed,
    tape::Tape,
    unhex32,
    wallet::Wallet,
    write_private, Hash, R,
};
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const HELP: &str = "FrozenOpus rehearsal (OPUS-REHEARSAL network, zero value, not reviewed)

frozen-opus node --data DIR [--listen IP:PORT] [--peer IP:PORT#PIN]... [--mine LOCK]
                 [--ai echo|http://127.0.0.1:PORT --model NAME|auto --payout LOCK [--price COINS]]
                 [--icelink LOCK|off]        check tapes for 20% of each block (AI nodes do, to --payout)
frozen-opus speed [--ai http://127.0.0.1:PORT]   what Frozen AI model this device can run, and how fast
frozen-opus wallet new|restore FILE          create a wallet, or rebuild one from its backup code
frozen-opus wallet address FILE              a fresh lock to be paid on
frozen-opus wallet private FILE [WORD]...    details to hide from AI nodes (names, addresses, employer)
frozen-opus wallet balance FILE --node ADDR
frozen-opus wallet send FILE LOCK COINS --node ADDR
frozen-opus wallet hide FILE COINS --node ADDR          move coins into the private pool
frozen-opus wallet private-address FILE COINS           a one-time address to be paid COINS on, privately
frozen-opus wallet send-private FILE ADDRESS --node ADDR      pay a private address from the pool
frozen-opus wallet send-private FILE LOCK COINS --node ADDR   pay a public lock from the pool
frozen-opus wallet heal FILE --node ADDR     move to new keys that old copies can't derive
frozen-opus wallet release FILE --node ADDR  send AI payments that no job used
frozen-opus offers --node ADDR               AI nodes that can be reached through this node
frozen-opus ask FILE PROMPT --node ADDR [--worker ID] [--local-ai URL --local-model NAME] [--dry-run] [--private]
frozen-opus receipt ID --node ADDR           is an AI answer's receipt on the chain?
frozen-opus tape FILE.wav --node ADDR        the newest block's five-minute tape
frozen-opus miners --node ADDR               who mined the chain
frozen-opus sound ID FILE.wav|FILE.svg       the sound or picture of a payment or block
frozen-opus sound check FILE.wav [ID]        read the id back from a sound

Payments are public unless you use the private pool. Miners and AI nodes are always public:
they sign with the identity kept in DIR/identity.key.

ADDR is IP:PORT#PIN, printed by `node` when it starts.
The wallet passphrase comes from FROZEN_OPUS_PASS, or is asked for.";

struct Args(Vec<String>);
impl Args {
    fn all(&mut self, name: &str) -> R<Vec<String>> {
        let mut v = vec![];
        while let Some(i) = self.0.iter().position(|a| a == name) {
            self.0.remove(i);
            if i >= self.0.len() {
                return Err(format!("{name} needs a value"));
            }
            v.push(self.0.remove(i));
        }
        Ok(v)
    }
    fn opt(&mut self, name: &str) -> R<Option<String>> {
        Ok(self.all(name)?.pop())
    }
    fn need(&mut self, name: &str) -> R<String> {
        self.opt(name)?.ok_or_else(|| format!("{name} is missing"))
    }
    fn flag(&mut self, name: &str) -> bool {
        let n = self.0.len();
        self.0.retain(|a| a != name);
        self.0.len() != n
    }
    fn next(&mut self, what: &str) -> R<String> {
        if self.0.is_empty() || self.0[0].starts_with("--") {
            Err(format!("{what} is missing"))
        } else {
            Ok(self.0.remove(0))
        }
    }
    fn end(&self) -> R<()> {
        self.0
            .first()
            .map_or(Ok(()), |a| Err(format!("unexpected: {a}")))
    }
}

fn ask_line(prompt: &str) -> R<String> {
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let mut s = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut s)
        .map_err(|e| e.to_string())?;
    Ok(s.trim_end_matches(['\r', '\n']).into())
}
fn passphrase() -> R<String> {
    std::env::var("FROZEN_OPUS_PASS").or_else(|_| ask_line("Passphrase (shown as you type): "))
}
fn coins(s: &str) -> R<u64> {
    let bad = || format!("{s} is not an amount");
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    if part.len() > 8
        || !(whole.to_string() + part)
            .bytes()
            .all(|b| b.is_ascii_digit())
        || whole.is_empty()
    {
        return Err(bad());
    }
    let part: u64 = format!("{part:0<8}").parse().map_err(|_| bad())?;
    whole
        .parse::<u64>()
        .ok()
        .and_then(|w| w.checked_mul(ATOMS)?.checked_add(part))
        .ok_or_else(bad)
}
fn show(atoms: u64) -> String {
    format!("{}.{:08}", atoms / ATOMS, atoms % ATOMS)
}
/// Read a private file, or make it on first use.
fn keep(path: &Path, make: impl Fn() -> R<Vec<u8>>) -> R<Vec<u8>> {
    if let Ok(b) = std::fs::read(path) {
        return Ok(b);
    }
    let b = make()?;
    write_private(path, &b)?;
    Ok(b)
}

fn node(mut a: Args) -> R<()> {
    let dir = PathBuf::from(a.need("--data")?);
    let listen = a
        .opt("--listen")?
        .unwrap_or_else(|| "127.0.0.1:47201".into());
    let peers = a.all("--peer")?;
    let mine = a.opt("--mine")?.map(|l| unhex32(&l)).transpose()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let signer = || -> R<qoin_crypto::Secret> {
        let key = keep(&dir.join("identity.key"), || {
            Ok(qoin_crypto::create(qoin_crypto::ML)?.to_vec())
        })?;
        let public = qoin_crypto::public(qoin_crypto::ML, &key)?;
        println!(
            "Public identity: {}",
            hex::encode(frozen_opus::identity(&public))
        );
        Ok(qoin_crypto::Secret::new(key))
    };
    let worker = match a.opt("--ai")? {
        None => None,
        Some(url) => {
            let mut model = a.need("--model")?;
            if model == "auto" {
                model = choose(&url)?;
            }
            let pay_to = unhex32(&a.need("--payout")?)?;
            let price = coins(&a.opt("--price")?.unwrap_or_else(|| "0".into()))?;
            let brain = if url == "echo" {
                Brain::Echo
            } else {
                Brain::local(&url, &model)?
            };
            let mut w = Worker::new(brain, model, price, pay_to, signer()?);
            match w.brain.speed() {
                Ok(s) => {
                    println!("{} writes {s:.1} tokens a second here.", w.model);
                    w.speed = (s * 10.0).round() as u32;
                }
                Err(e) if url != "echo" => return Err(format!("could not time {}: {e}", w.model)),
                Err(_) => {}
            }
            Some(w)
        }
    };
    let icelink = match a.opt("--icelink")?.as_deref() {
        None => worker.as_ref().map(|w| w.pay_to),
        Some("off") => None,
        Some(l) => Some(unhex32(l)?),
    };
    a.end()?;
    let raw = keep(&dir.join("node.key"), || {
        Ok(Identity::generate().to_bytes().to_vec())
    })?;
    let id = Identity::from_bytes(raw[..].try_into().map_err(|_| "damaged node.key")?);
    let (ep, events) = Endpoint::open(&listen, id, true)?;
    println!(
        "OPUS-REHEARSAL, zero value. Node address: {}#{}",
        ep.addr(),
        hex::encode(ep.pin())
    );
    let n = Node::start(ep, events, Some(&dir), worker, peers)?;
    let mine = match mine {
        Some(l) => Some((l, signer()?)),
        None => None,
    };
    if mine.is_some() || icelink.is_some() {
        n.work(mine, icelink)?;
    }
    let mut last = None;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let (blocks, tip, peers, offers) = n.status();
        if last != Some((blocks, tip, peers, offers)) {
            println!(
                "blocks {blocks}  tip {}  peers {peers}  AI nodes {offers}",
                hex::encode(tip)
            );
            last = Some((blocks, tip, peers, offers));
        }
    }
}

/// Bring the wallet up to date: drop confirmed payments, resend the others.
fn sync(w: &mut Wallet, c: &Client) -> R<(Vec<LockInfo>, Option<View>)> {
    let view = if w.has_notes() { Some(c.pool()?) } else { None };
    let from: Vec<Hash> = w
        .sent()
        .iter()
        .chain(w.held())
        .flat_map(|t| t.body.from.clone())
        .collect();
    let done: Vec<Hash> = from
        .iter()
        .zip(c.locks(&from)?.2)
        .filter(|x| x.1.retired)
        .map(|x| *x.0)
        .collect();
    w.settle(|x| done.contains(x) || view.as_ref().is_some_and(|v| v.spent(x)))?;
    for tx in w.sent().to_vec() {
        if let Err(e) = c.submit(&tx) {
            if e == pool::UNKNOWN_ROOT {
                w.forget_private(&tx.id())?;
                eprintln!("note: a competing block undid the pool a private payment was built on. Nothing was spent. Send it again.");
                continue;
            }
            eprintln!("note: a signed payment is still waiting: {e}");
        }
    }
    if !w.held().is_empty() {
        eprintln!("note: {} signed AI payment(s) weren't used yet. The next `ask` to that node reuses them, or `wallet release` sends them.", w.held().len());
    }
    Ok((c.locks(&w.locks())?.2, view))
}
fn sent(c: &Client, tx: &Tx) -> R<()> {
    c.submit(tx)?;
    println!(
        "Sent. Fee {}. Payment {}",
        show(tx.body.fee),
        hex::encode(tx.id())
    );
    Ok(())
}

fn wallet(mut a: Args) -> R<()> {
    let what = a.next("wallet command")?;
    let file = PathBuf::from(a.next("wallet file")?);
    match what.as_str() {
        "new" | "restore" => {
            let backup = if what == "restore" {
                Some(unhex32(ask_line("Backup code: ")?.trim())?)
            } else {
                None
            };
            let node = a.opt("--node")?;
            a.end()?;
            let client = match (&backup, node) {
                (Some(_), None) => return Err("restore needs --node to look for your coins".into()),
                (_, n) => n.map(|n| Client::connect(&n)).transpose()?,
            };
            let (mut w, code) = Wallet::create(&file, &passphrase()?, backup)?;
            if backup.is_some() {
                let c = client.expect("checked above");
                w.rescan(|ls| Ok(c.locks(ls)?.2))?;
                w.rescan_private(&c.pool()?)?;
                println!(
                    "Restored {} live locks. Use only one copy of a wallet at a time.",
                    w.locks().len()
                );
                println!("Your private-details list isn't in the backup code. Add it again with `wallet private`.");
            } else {
                println!("Backup code, write it down: {}", *code);
                println!(
                    "Anyone with it can take the coins. After `wallet heal` you get a new one."
                );
            }
        }
        "address" => {
            a.end()?;
            println!(
                "{}",
                hex::encode(Wallet::open(&file, &passphrase()?)?.address()?)
            );
        }
        "private-address" => {
            let atoms = coins(&a.next("amount")?)?;
            a.end()?;
            let notes = Wallet::open(&file, &passphrase()?)?.private_address(atoms)?;
            println!("{}", pool::address(&notes));
        }
        "private" => {
            let mut w = Wallet::open(&file, &passphrase()?)?;
            if !a.0.is_empty() {
                w.set_private(std::mem::take(&mut a.0))?;
            }
            println!("Hidden from AI nodes: {}", w.private().join("; "));
        }
        "balance" | "send" | "hide" | "send-private" | "heal" | "release" => {
            let c = a.need("--node")?;
            let (mut to, mut notes, mut atoms) = (vec![], vec![], 0);
            match what.as_str() {
                "hide" => atoms = coins(&a.next("amount")?)?,
                "send" | "send-private" => {
                    let target = a.next("lock or private address")?;
                    if target.starts_with("fzp1") {
                        if what == "send" {
                            return Err("that is a private address: use send-private".into());
                        }
                        notes = pool::parse_address(&target)?;
                    } else {
                        to.push(Out {
                            lock: unhex32(&target)?,
                            atoms: coins(&a.next("amount")?)?,
                        });
                    }
                }
                _ => {}
            }
            a.end()?;
            let mut w = Wallet::open(&file, &passphrase()?)?;
            if what == "release" {
                w.release()?;
            }
            let c = Client::connect(&c)?;
            let (info, view) = sync(&mut w, &c)?;
            match what.as_str() {
                "send" => {
                    let tx = w.pay(&info, to)?;
                    sent(&c, &tx)?;
                    println!("The key that signed is gone; the change is on a new lock.");
                }
                "hide" => {
                    let tx = w.hide(&info, atoms)?;
                    sent(&c, &tx)?;
                    println!("Everyone can see this deposit. Wait before you spend it: the more notes others add, the better yours is hidden.");
                }
                "send-private" => {
                    let view = view.ok_or("this wallet has no private coins: use hide first")?;
                    let tx = w.pay_private(&view, to, notes)?;
                    sent(&c, &tx)?;
                }
                "heal" => {
                    let (tx, code) = w.heal(&info, view.as_ref())?;
                    println!("New backup code, write it down: {}", *code);
                    if let Some(tx) = tx {
                        c.submit(&tx)?;
                    }
                    println!("Old copies stop working for these coins once the next block confirms the move.");
                }
                _ => {
                    println!("Ready    {}", show(info.iter().map(|i| i.atoms).sum()));
                    println!("Maturing {}", show(info.iter().map(|i| i.immature).sum()));
                    if let Some(v) = &view {
                        let units = w.hidden(v).into_iter().map(|m| m.units);
                        println!("Private  {}", show(pool::atoms(units)));
                    }
                    println!("Payments waiting for a block: {}", w.sent().len());
                }
            }
        }
        _ => return Err(format!("unknown wallet command {what}")),
    }
    Ok(())
}

/// Time the Frozen AI models a local server has, best first, and take the
/// first that is fast enough. If none is, take the fastest.
fn choose(url: &str) -> R<String> {
    let names = Brain::models(url)?;
    let ram = speed::ram_gb().unwrap_or(f64::MAX);
    let mut best: Option<(f64, String)> = None;
    for t in speed::TIERS.iter().rev().filter(|t| t.ram <= ram) {
        let Some(name) = names.iter().find(|n| t.is(n)) else {
            continue;
        };
        match Brain::local(url, name)?.speed() {
            Ok(s) => {
                println!("{name}: {s:.1} tokens a second");
                if s >= speed::COMFORTABLE {
                    return Ok(name.clone());
                }
                if best.as_ref().is_none_or(|b| s > b.0) {
                    best = Some((s, name.clone()));
                }
            }
            Err(e) => println!("{name}: {e}"),
        }
    }
    best.map(|b| b.1).ok_or_else(|| {
        format!(
            "that server has none of the Frozen AI models this device can run. It has: {}",
            names.join(", ")
        )
    })
}
fn speeds(mut a: Args) -> R<()> {
    let ai = a.opt("--ai")?;
    a.end()?;
    let fast = speed::memory_gb_per_second();
    let ram = speed::ram_gb();
    match ram {
        Some(r) => println!("Memory: {r:.1} GB, read at {fast:.1} GB a second"),
        None => println!("Memory read at {fast:.1} GB a second; its size is unknown here"),
    }
    let ram = ram.unwrap_or(0.0);
    println!("Speed limit set by memory (an estimate, no model was run):");
    for t in &speed::TIERS {
        let s = t.estimate(fast);
        let note = if t.ram > ram {
            format!("needs {} GB", t.ram)
        } else {
            format!("at most {s:.0} tokens a second")
        };
        println!("  {:8} {:14} {note}", t.name, t.model);
    }
    match speed::pick(ram, fast) {
        Some(t) => println!("Pick for this device: {} ({})", t.name, t.model),
        None => println!("Too small for a model. It can still pass prompts on and check tapes."),
    }
    if let Some(url) = ai {
        println!("Measured with your AI server:");
        println!("Best choice: {}", choose(&url)?);
    }
    Ok(())
}

fn offers(mut a: Args) -> R<()> {
    let c = Client::connect(&a.need("--node")?)?;
    a.end()?;
    for o in c.offers()? {
        println!(
            "{}  {} coins  {}  {}",
            hex::encode(o.worker()),
            show(o.price),
            o.model,
            match o.speed {
                0 => "speed unknown".into(),
                s => format!("says {}.{} tokens a second", s / 10, s % 10),
            }
        );
    }
    Ok(())
}

fn ask(mut a: Args) -> R<()> {
    let node = a.need("--node")?;
    let worker = a.opt("--worker")?.map(|w| unhex32(&w)).transpose()?;
    let dry = a.flag("--dry-run");
    let private = a.flag("--private");
    let local = a.opt("--local-ai")?;
    let model = a.opt("--local-model")?.unwrap_or_else(|| "local".into());
    let file = PathBuf::from(a.next("wallet file")?);
    let prompt = a.next("prompt")?;
    a.end()?;
    let mut w = Wallet::open(&file, &passphrase()?)?;
    let found = match local {
        None => vec![],
        // If the local model can't do its part, stop: don't quietly send more than expected.
        Some(url) => scrub::parse_detected(
            &prompt,
            &Brain::local(&url, &model)?.answer(&scrub::detector_prompt(&prompt))?,
        )?,
    };
    let s = scrub::scrub(&prompt, w.private(), &found);
    eprintln!(
        "Replaced {} details. This is what the AI node will read:\n---\n{}\n---",
        s.count(),
        s.text
    );
    if dry {
        return Ok(());
    }
    let c = Client::connect(&node)?;
    let all = c.offers()?;
    let offer = match worker {
        Some(id) => all.into_iter().find(|o| o.worker() == id),
        None => all.into_iter().min_by_key(|o| o.price),
    }
    .ok_or("no AI node available")?;
    let payment = if offer.price == 0 {
        None
    } else {
        let (info, view) = sync(&mut w, &c)?;
        eprintln!("Paying {} to {}", show(offer.price), offer.model);
        let price = Out {
            lock: offer.pay_to,
            atoms: offer.price,
        };
        Some(if private {
            let view = view.ok_or("this wallet has no private coins: use hide first")?;
            w.pay_for_job_private(&view, price)?
        } else {
            w.pay_for_job(&info, price)?
        })
    };
    // A key for this prompt only. Both sides destroy it afterwards.
    let key = c.job_key(offer.worker())?;
    let job = ai::ask(&offer, &key, &s.text, payment)?;
    let (answer, receipt) = c.ask(offer.worker(), &job)?;
    println!("{}", s.restore(&answer));
    eprintln!("Receipt {}", hex::encode(receipt));
    Ok(())
}
fn receipt(mut a: Args) -> R<()> {
    let c = Client::connect(&a.need("--node")?)?;
    let id = unhex32(&a.next("receipt")?)?;
    a.end()?;
    match c.noted(id)? {
        Some(h) => println!("On the chain, in block {h}."),
        None => println!("Not on the chain yet."),
    }
    Ok(())
}
fn tape(mut a: Args) -> R<()> {
    let c = Client::connect(&a.need("--node")?)?;
    let file = PathBuf::from(a.next("file")?);
    a.end()?;
    let h = c.newest()?.ok_or("there are no blocks yet")?;
    let t = Tape::new(h.tape());
    let out = std::fs::File::create(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    t.write_wav(std::io::BufWriter::new(out))?;
    println!(
        "Block {}: {} Hz until second 296. Beats: {} and {} Hz on side A, {} Hz on side B. Use headphones.",
        h.height,
        t.tone(10).0,
        t.tone(10).1,
        t.tone(100).1,
        t.tone(200).1
    );
    Ok(())
}

fn miners(mut a: Args) -> R<()> {
    let c = Client::connect(&a.need("--node")?)?;
    a.end()?;
    for (who, blocks) in c.miners()? {
        println!("{}  {blocks} blocks", hex::encode(who));
    }
    Ok(())
}

fn sounds(mut a: Args) -> R<()> {
    let id = a.next("id")?;
    let file = PathBuf::from(a.next("file")?);
    let failed = |e: std::io::Error| format!("{}: {e}", file.display());
    if id == "check" {
        let want = a.next("id").ok().map(|i| unhex32(&i)).transpose()?;
        a.end()?;
        let heard = sound::listen(&sound::unwav(&std::fs::read(&file).map_err(failed)?)?)?;
        println!("{}", hex::encode(heard));
        return match want {
            Some(w) if w != heard => Err("that is the sound of something else".into()),
            Some(_) => {
                println!("It matches.");
                Ok(())
            }
            None => Ok(()),
        };
    }
    a.end()?;
    let id = unhex32(&id)?;
    let out = match file.extension().and_then(|e| e.to_str()) {
        Some("wav") => sound::wav(&sound::play(&id)),
        Some("svg") => sound::svg(&id).into_bytes(),
        _ => return Err("the file must end in .wav or .svg".into()),
    };
    std::fs::write(&file, out).map_err(failed)
}

fn main() {
    let mut a = Args(std::env::args().skip(1).collect());
    let r = match a.next("command").as_deref() {
        Ok("node") => node(a),
        Ok("wallet") => wallet(a),
        Ok("offers") => offers(a),
        Ok("ask") => ask(a),
        Ok("speed") => speeds(a),
        Ok("receipt") => receipt(a),
        Ok("tape") => tape(a),
        Ok("miners") => miners(a),
        Ok("sound") => sounds(a),
        _ => {
            println!("{HELP}");
            return;
        }
    };
    if let Err(e) = r {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}
