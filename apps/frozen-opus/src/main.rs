use frozen_opus::{
    ai::{self, Brain, Worker},
    ledger::{LockInfo, Out, Tx, ATOMS},
    link::Endpoint,
    node::{Client, Node},
    pool::{self, View},
    scrub,
    seal::Identity,
    sound, unhex32,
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
                 [--ai echo|http://127.0.0.1:PORT --model NAME --payout LOCK [--price COINS]]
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
            let model = a.need("--model")?;
            let pay_to = unhex32(&a.need("--payout")?)?;
            let price = coins(&a.opt("--price")?.unwrap_or_else(|| "0".into()))?;
            let brain = if url == "echo" {
                Brain::Echo
            } else {
                Brain::local(&url, &model)?
            };
            Some(Worker::new(brain, model, price, pay_to, signer()?))
        }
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
    if let Some(l) = mine {
        n.mine(l, signer()?)?;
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

fn offers(mut a: Args) -> R<()> {
    let c = Client::connect(&a.need("--node")?)?;
    a.end()?;
    for o in c.offers()? {
        println!(
            "{}  {} coins  {}",
            hex::encode(o.worker()),
            show(o.price),
            o.model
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
    let job = ai::ask(&offer, &s.text, payment)?;
    println!("{}", s.restore(&c.ask(offer.worker(), &job)?));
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
