//! Frostwavez practice rounds. One computer plays all six seats and VIRGO.
//! The coins are worth nothing. This is not part of any QOIN network.
mod round;
mod tape;

use qoin_primitives::{monetary::display, Hash};
use round::*;
use serde_json::{json, Value};
use std::{
    env,
    error::Error,
    fs::{self, File, OpenOptions},
    io::{BufWriter, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tape::{beat, face, hear_key, sign_of, tone, SIGNS};

pub type R<T> = Result<T, Box<dyn Error>>;

/// Every hash here names what it is for, so none can stand in for another.
pub fn hash(kind: &[u8], parts: &[&[u8]]) -> Hash {
    let mut all: Vec<&[u8]> = vec![NETWORK.as_bytes(), b"/", kind, b"/"];
    all.extend(parts);
    qoin_primitives::hash(&all)
}
fn random() -> R<Hash> {
    let mut n = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut n)?;
    Ok(n)
}
fn now() -> R<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
fn drand(round: u64) -> R<Vec<u8>> {
    // A round can take a moment to reach every server.
    for host in ["api.drand.sh", "api2.drand.sh", "api3.drand.sh"].iter().cycle().take(9) {
        let url = format!("https://{host}/v2/beacons/quicknet/rounds/{round}");
        let out = Command::new("curl").args(["-fsS", "-m", "8", &url]).output()?;
        let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        if v["round"] == round {
            let sig = hex::decode(v["signature"].as_str().ok_or("drand signature")?)?;
            if sig.len() == 48 {
                return Ok(sig);
            }
        }
        sleep(Duration::from_secs(1));
    }
    Err(format!("couldn't get drand round {round}. Check the internet connection.").into())
}

fn folder() -> R<PathBuf> {
    if let Some(d) = env::var_os("FROSTWAVEZ_DIR") {
        return Ok(d.into());
    }
    Ok(Path::new(&env::var_os("HOME").ok_or("HOME")?).join(".local/share/finux-qoin/frostwavez"))
}
fn save_new(path: &Path, text: &str) -> R<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    f.write_all(text.as_bytes())?;
    Ok(f.sync_all()?)
}
/// The seat this computer's speed earns. The cut-offs are for practice only.
fn my_seat() -> R<u64> {
    let mut rx = engine()?;
    let start = Instant::now();
    for n in 0..24u8 {
        rx.calculate(&[n]);
    }
    let speed = 24.0 / start.elapsed().as_secs_f64();
    let i = [25.0, 50.0, 100.0, 200.0, 400.0].iter().filter(|&&x| speed >= x).count();
    println!("This computer does about {speed:.0} hashes a second, so it takes seat {}.", SEATS[i]);
    Ok(SEATS[i])
}
fn devices(dir: &Path) -> R<(Vec<Device>, u64)> {
    let path = dir.join("secrets.json");
    if !path.exists() {
        if dir.join("rounds.jsonl").exists() {
            return Err("secrets.json is missing, so these rounds can't go on".into());
        }
        let secrets = SEATS.iter().map(|_| random().map(hex::encode)).collect::<R<Vec<_>>>()?;
        save_new(&path, &json!({"network": NETWORK, "you": my_seat()?, "secrets": secrets}).to_string())?;
    }
    let v: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let list = v["secrets"].as_array().ok_or("secrets")?;
    if v["network"] != NETWORK || list.len() != SEATS.len() {
        return Err("not a Frostwavez practice secrets file".into());
    }
    let mut out = Vec::new();
    for (seat, s) in SEATS.into_iter().zip(list) {
        let s: Hash = hex::decode(s.as_str().ok_or("secret")?)?.try_into().map_err(|_| "secret length")?;
        out.push(Device::new(seat, s));
    }
    Ok((out, v["you"].as_u64().ok_or("your seat")?))
}
fn read(path: &Path) -> R<(Vec<Value>, u64)> {
    let text = fs::read_to_string(path).map_err(|_| "no rounds yet. Run: frostwavez mine 1")?;
    let lines = text.lines().map(serde_json::from_str).collect::<Result<Vec<Value>, _>>()?;
    Ok((lines, text.len() as u64))
}
fn replay(lines: &[Value], rx: &mut qoin_pow::Engine, mut each: impl FnMut(&Value, Accepted) -> R<()>) -> R<State> {
    let mut s = State::open(lines.first().ok_or("empty file")?)?;
    for v in &lines[1..] {
        let n = s.height;
        let a = accept(&mut s, v, rx).map_err(|e| format!("round {n} refused: {e}"))?;
        each(v, a)?;
    }
    Ok(s)
}

fn mine(count: u64, silent: bool) -> R<()> {
    let dir = folder()?;
    fs::create_dir_all(&dir)?;
    let path = dir.join("rounds.jsonl");
    let (devices, you) = devices(&dir)?;
    if !path.exists() {
        save_new(&path, &format!("{}\n", first_line(&devices)))?;
    }
    let (lines, mut size) = read(&path)?;
    let mut rx = engine()?;
    let mut s = replay(&lines, &mut rx, |_, _| Ok(()))?;
    let mine = s.members.iter().position(|m| m.seat == you).ok_or("your seat")?;
    let sign = sign_of(&s.members[mine].birth);
    println!("Practice only. These coins are worth nothing.");
    println!("You are seat {you}, a {} device with a {} Hz beat.\n", SIGNS[sign], beat(you) as f64 / 1e9);
    for _ in 0..count {
        let f = face(s.height);
        println!("Round {} | face {} {} | {} Hz", s.height, f + 1, SIGNS[f], tone(f));
        let sealed = seal(&s, &devices, random()?, now()?)?;
        println!("  VIRGO sealed its number. Watchers signed. Waiting for drand round {}.", sealed.drand_round);
        if now()? >= drand_time(sealed.drand_round) {
            return Err("signing took too long: the drand round was already out. Try again.".into());
        }
        while now()? <= drand_time(sealed.drand_round) {
            sleep(Duration::from_millis(200));
        }
        let sig = drand(sealed.drand_round)?;
        println!("  {}", if silent { "VIRGO won't show its number. Going on with drand alone." } else { "VIRGO showed its number and it matches." });
        let (line, tries) = race(&s, &devices, &sealed, &sig, !silent, &mut rx)?;
        let a = accept(&mut s, &line, &mut rx)?;
        let text = format!("{line}\n");
        let mut out = OpenOptions::new().append(true).open(&path)?;
        if out.metadata()?.len() != size {
            return Err("another Frostwavez is writing to this file. Nothing was added.".into());
        }
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        size += text.len() as u64;
        let m = &s.members[a.member];
        let who = if a.member == mine { "You win".to_owned() } else { format!("Seat {} wins", m.seat) };
        println!("  {who} {} practice coins after {tries} tries. Next key: {}…", display(REWARD), &hex::encode(a.next)[..16]);
        if sign_of(&m.birth) == f {
            println!("  ✦ The face glows: a {} device won on its own sign.", SIGNS[f]);
        }
    }
    println!();
    for (i, m) in s.members.iter().enumerate() {
        println!("Seat {:>2}  {:<11} {:>16}{}", m.seat, SIGNS[sign_of(&m.birth)], display(m.coins), if i == mine { "  you" } else { "" });
    }
    Ok(())
}
fn verify(online: bool) -> R<()> {
    let (lines, _) = read(&folder()?.join("rounds.jsonl"))?;
    let s = replay(&lines, &mut engine()?, |v, _| {
        let n = v["drand_round"].as_u64().ok_or("drand round")?;
        if online && v["drand"] != hex::encode(drand(n)?) {
            return Err(format!("drand round {n} isn't what drand published").into());
        }
        Ok(())
    })?;
    println!("All {} rounds check out{}.", s.height, if online { ", and every drand number is the published one" } else { "" });
    Ok(())
}
fn wav(round: u64, file: &str) -> R<()> {
    let (lines, _) = read(&folder()?.join("rounds.jsonl"))?;
    let end = usize::try_from(round)?.checked_add(2).filter(|&n| n <= lines.len()).ok_or("no such round")?;
    let mut last = None;
    replay(&lines[..end], &mut engine()?, |_, a| {
        last = Some(a);
        Ok(())
    })?;
    let a = last.ok_or("no such round")?;
    let mut out = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(file)?);
    a.tape.write_wav(&a.next, &mut out)?;
    out.flush()?;
    println!("Saved the winner's five minutes. Use headphones to hear the beat.");
    Ok(())
}
fn run() -> R<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["mine"] => mine(1, false),
        ["mine", n] => mine(n.parse()?, false),
        ["mine", n, "--virgo-silent"] => mine(n.parse()?, true),
        ["verify"] => verify(false),
        ["verify", "--online"] => verify(true),
        ["wav", round, file] => wav(round.parse()?, file),
        ["key", file] => {
            let key = hear_key(&fs::read(file)?).ok_or("no key in the last 4 seconds")?;
            println!("{}", hex::encode(key));
            Ok(())
        }
        _ => Err("frostwavez mine [COUNT [--virgo-silent]] | verify [--online] | wav ROUND FILE | key FILE".into()),
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
