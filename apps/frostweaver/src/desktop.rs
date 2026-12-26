//! Local desktop for QDEV and QTST. Wallet secrets never reach the node.
mod phase;
use eframe::egui::{self, Color32, Pos2, RichText, Stroke, Vec2};
use qoin_consensus::{parse_hash, Block, Payment};
use qoin_p2p::rpc;
use qoin_pow::Worker;
use qoin_primitives::{monetary::display, tape_b::*, Hash};
use qoin_wallet::{address, new, restore, unlock};
use std::{
    env,
    path::Path,
    process::{Child, Command},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, Zeroizing};
type R<T> = Result<T, String>;
const CYAN: Color32 = Color32::from_rgb(0, 229, 255);
const HEAT: Color32 = Color32::from_rgb(255, 109, 0);
const PANEL: Color32 = Color32::from_rgb(8, 11, 16);
fn err(e: impl ToString) -> String {
    e.to_string()
}
fn block(port: u16, height: u64) -> R<Block> {
    Ok(Block::parse(
        &hex::decode(rpc(port, &format!("get {height}"))?).map_err(err)?,
    )?)
}
fn short(s: &str) -> &str {
    s.get(..16).unwrap_or(s)
}
fn temperature() -> Option<i32> {
    let mut temps = vec![];
    for e in std::fs::read_dir("/sys/class/thermal").ok()?.flatten() {
        if e.file_name().to_string_lossy().starts_with("thermal_zone") {
            if let Ok(t) = std::fs::read_to_string(e.path().join("temp")) {
                if let Ok(v) = t.trim().parse::<i32>() {
                    if v > 0 {
                        temps.push(v / 1000)
                    }
                }
            }
        }
    }
    temps.into_iter().max()
}
struct Job {
    port: u16,
    net: Hash,
    miner: Hash,
    tx: Option<Payment>,
    count: u32,
    delay: u64,
    limit: i32,
}
enum Event {
    Reveal(u64),
    Template(Hash),
    Phase(Hash, bool, u32, bool),
    Hash,
    Accepted(String),
    End(R<String>),
}
impl Job {
    fn run(mut self, stop: Arc<AtomicBool>, events: &mpsc::Sender<Event>) -> R<String> {
        let mut worker = Worker::default();
        for _ in 0..self.count {
            let tx = self
                .tx
                .take()
                .map_or("-".into(), |t| hex::encode(t.bytes()));
            let template = rpc(
                self.port,
                &format!("template {} {tx}{}", hex::encode(self.miner), std::env::var("QOIN_TONE").map_or(String::new(), |hz| format!(" {hz}"))),
            )?;
            let mut b = Block::parse(&hex::decode(template).map_err(err)?)?;
            if b.miner != self.miner
                || b.tx.as_ref().map_or("-".into(), |p| hex::encode(p.bytes())) != tx
            {
                return Err("Template changed".into());
            }
            if self.net == qoin_consensus::qtst() {
                events.send(Event::Template(b.h.prev_block_id)).map_err(err)?;
                let line = phase::run(self.port, b, &mut worker, self.delay, |tick| {
                    if stop.load(Ordering::Relaxed) {
                        return Err("Stopped. No payout for this unfinished round.".into());
                    }
                    match tick {
                        phase::Tick::Phase(seed, second, sec, solved) => {
                            if temperature().is_some_and(|t| t >= self.limit) {
                                return Err("Thermal limit reached".into());
                            }
                            events
                                .send(Event::Phase(seed, second, sec, solved))
                                .map_err(err)?;
                        }
                        phase::Tick::Reveal(n) => events.send(Event::Reveal(n)).map_err(err)?,
                        phase::Tick::Hash => events.send(Event::Hash).map_err(err)?,
                        phase::Tick::Check => {}
                    }
                    Ok(())
                })?;
                events.send(Event::Accepted(line)).map_err(err)?;
                continue;
            }
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Ok("Stopped".into());
                }
                if temperature().is_some_and(|t| t >= self.limit) {
                    return Ok("Thermal limit reached".into());
                }
                let found = worker.valid(&b.h, &self.net)?;
                events.send(Event::Hash).map_err(err)?;
                thread::sleep(Duration::from_millis(self.delay));
                if stop.load(Ordering::Relaxed) {
                    return Ok("Stopped".into());
                }
                if found {
                    break;
                }
                b.h.nonce = b.h.nonce.checked_add(1).ok_or("Nonce exhausted")?;
            }
            let line = rpc(self.port, &format!("submit {}", hex::encode(b.bytes())))
                .map_err(|e| format!("Rejected {e}"))?;
            events.send(Event::Accepted(line)).map_err(err)?;
        }
        Ok("Job complete".into())
    }
}
// A regular dodecahedron: twenty vertices, twelve pentagonal faces.
const DODECA_VERTICES: [[f32; 3]; 20] = [
    [-1.0000000, -1.0000000, -1.0000000],
    [-1.0000000, -1.0000000, 1.0000000],
    [-1.0000000, 1.0000000, -1.0000000],
    [-1.0000000, 1.0000000, 1.0000000],
    [1.0000000, -1.0000000, -1.0000000],
    [1.0000000, -1.0000000, 1.0000000],
    [1.0000000, 1.0000000, -1.0000000],
    [1.0000000, 1.0000000, 1.0000000],
    [0.0000000, -0.6180340, -1.6180340],
    [-0.6180340, -1.6180340, 0.0000000],
    [-1.6180340, 0.0000000, -0.6180340],
    [0.0000000, -0.6180340, 1.6180340],
    [-0.6180340, 1.6180340, 0.0000000],
    [-1.6180340, 0.0000000, 0.6180340],
    [0.0000000, 0.6180340, -1.6180340],
    [0.6180340, -1.6180340, 0.0000000],
    [1.6180340, 0.0000000, -0.6180340],
    [0.0000000, 0.6180340, 1.6180340],
    [0.6180340, 1.6180340, 0.0000000],
    [1.6180340, 0.0000000, 0.6180340],
];
const DODECA_FACES: [[usize; 5]; 12] = [
    [1, 9, 0, 10, 13],
    [14, 8, 0, 10, 2],
    [4, 8, 0, 9, 15],
    [17, 11, 1, 13, 3],
    [15, 9, 1, 11, 5],
    [13, 10, 2, 12, 3],
    [18, 12, 2, 14, 6],
    [18, 12, 3, 17, 7],
    [5, 15, 4, 16, 19],
    [14, 8, 4, 16, 6],
    [17, 11, 5, 19, 7],
    [19, 16, 6, 18, 7],
];

fn frost_solid(
    p: &egui::Painter,
    center: Pos2,
    radius: f32,
    angle: f32,
    complete: usize,
    color: Color32,
) {
    let (s, c) = angle.sin_cos();
    let points = DODECA_VERTICES.map(|[x, y, z]| {
        let rx = c * x + s * z;
        let rz = -s * x + c * z;
        let ry = 0.88 * y - 0.48 * rz;
        center + Vec2::new(rx, ry) * (radius / 1.75)
    });
    for (i, face) in DODECA_FACES.iter().enumerate() {
        let mut outline: Vec<_> = face.iter().map(|&j| points[j]).collect();
        outline.push(points[face[0]]);
        let visible = i < complete;
        p.add(egui::Shape::line(
            outline,
            Stroke::new(
                if visible { 1.7 } else { 0.6 },
                if visible { color } else { Color32::from_gray(32) },
            ),
        ));
    }
    for pt in points {
        p.circle_filled(pt, 1.7, color.gamma_multiply(0.7));
    }
}

// Ambient animation only. Never drive the miner or reproduce a 40 Hz flash.
fn light_level(ms: u32) -> u8 {
    let phase = (ms % 6000) as f32 * std::f32::consts::TAU / 6000.;
    (10. + 8. * (1. - phase.cos())).round() as u8
}

#[test]
fn light_pulse_is_slow_and_bounded() {
    assert_eq!(light_level(0), 10);
    assert_eq!(light_level(3000), 26);
    assert_eq!(light_level(6000), 10);
    for t in 0..6000 {
        assert!((10..=26).contains(&light_level(t)));
        assert!(light_level(t).abs_diff(light_level(t + 33)) <= 1);
    }
}

fn frost_closing_faces(ms: u32) -> usize {
    if ms < 296_000 {
        8
    } else {
        (8 + ((ms - 296_000) / 1000) as usize).min(12)
    }
}

#[test]
fn dodecahedron_closes_in_frostsync_window() {
    let mut edges = std::collections::BTreeSet::new();
    for face in DODECA_FACES {
        for i in 0..5 {
            let a = face[i];
            let b = face[(i + 1) % 5];
            edges.insert((a.min(b), a.max(b)));
        }
    }
    assert_eq!(edges.len(), 30);
    assert_eq!(frost_closing_faces(296_000), 8);
    assert_eq!(frost_closing_faces(299_000), 11);
    assert_eq!(frost_closing_faces(300_000), 12);
}

struct Desk {
    port: u16,
    peer: u16,
    tab: usize,
    net: Hash,
    height: u64,
    tip: Hash,
    issued: String,
    live: Option<(Hash, bool, u32, bool, Instant)>,
    live_parent: Option<Hash>,
    file: String,
    backup: String,
    handle: String,
    registered: String,
    password: Zeroizing<String>,
    owner: String,
    balance: String,
    to: String,
    amount: String,
    delay: u64,
    limit: i32,
    count: u32,
    notice: String,
    online: bool,
    last: Instant,
    start: Instant,
    stop: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<Event>>,
    hashes: u64,
    accepted: u64,
    rejected: u64,
    seconds: f64,
    viewed: u64,
    follow: bool,
    light_pulse: bool,
    selected: Option<Block>,
    tape: String,
    peer_info: String,
    player: Option<Child>,
}
impl Drop for Desk {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.mute()
    }
}
impl Desk {
    fn init(port: u16, peer: u16) -> Self {
        let now = Instant::now();
        Self {
            port,
            peer,
            tab: 0,
            net: [0; 32],
            height: 0,
            tip: [0; 32],
            issued: String::new(),
            live: None,
            live_parent: None,
            file: "qdev-a.wallet".into(),
            backup: "qdev-a.backup".into(),
            handle: String::new(),
            registered: String::new(),
            password: Zeroizing::new(String::new()),
            owner: String::new(),
            balance: String::new(),
            to: String::new(),
            amount: "133700000".into(),
            delay: 250,
            limit: 80,
            count: 1,
            notice: "Open My.Qoin to create or unlock a wallet.".into(),
            online: false,
            last: now - Duration::from_secs(2),
            start: now,
            stop: Arc::default(),
            rx: None,
            hashes: 0,
            accepted: 0,
            rejected: 0,
            seconds: 0.,
            viewed: 0,
            follow: true,
            light_pulse: false,
            selected: None,
            tape: String::new(),
            peer_info: String::new(),
            player: None,
        }
    }
    fn refresh(&mut self) -> R<()> {
        self.last = Instant::now();
        let status = rpc(self.port, "status")?;
        let fields: Vec<_> = status.split_whitespace().collect();
        if fields.len() != 7 || !matches!(fields[0], "QDEV" | "QTST") {
            return Err("Wrong network".into());
        }
        self.net = parse_hash(fields[1])?;
        self.height = fields[2].parse().map_err(err)?;
        self.tip = parse_hash(fields[3])?;
        self.issued = fields[4].into();
        if fields[0] == "QTST" && self.net != qoin_consensus::qtst() {
            return Err("Retired QTST node. Restart with updated launcher.".into());
        }

        self.peer_info = match rpc(self.peer, "status") {
            Ok(s)
                if s.split_whitespace()
                    .take(6)
                    .eq(fields.iter().take(6).copied()) =>
            {
                "Matching tip"
            }
            Ok(_) => "Different tip",
            Err(_) => "Offline",
        }
        .into();
        if !self.owner.is_empty() {
            if self.net == qoin_consensus::qtst() {
                self.registered = rpc(self.port, &format!("handle {}", self.owner))?;
            }
            self.balance = rpc(self.port, &format!("balance {}", self.owner))?
        }
        if self.height > 0 {
            if self.follow || self.viewed >= self.height {
                self.viewed = self.height - 1
            }
            self.selected = Some(block(self.port, self.viewed)?);
            self.tape = rpc(self.port, &format!("tape {}", self.viewed))?;
        } else {
            self.selected = None
        }
        Ok(())
    }
    fn relay(&self) -> R<String> {
        let path = env::current_exe().map_err(err)?.with_file_name("icelynx");
        let out = Command::new(path)
            .args([self.port.to_string(), "sync".into(), self.peer.to_string()])
            .output()
            .map_err(err)?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into());
        }
        Ok("Relay finished. Check peer tip.".into())
    }
    fn start_job(&mut self, payment: Option<Payment>) -> R<String> {
        if !self.online || self.rx.is_some() {
            return Err("Connect to a local node and finish the current job first".into());
        }
        let miner = parse_hash(&self.owner)?;
        let count = if payment.is_some() { 1 } else { self.count };
        let job = Job {
            port: self.port,
            net: self.net,
            miner,
            tx: payment,
            count,
            delay: self.delay,
            limit: self.limit,
        };
        self.hashes = 0;
        self.start = Instant::now();
        self.seconds = 0.;
        let (tx, rx) = mpsc::channel();
        self.stop = Arc::default();
        let stop = self.stop.clone();
        self.rx = Some(rx);
        thread::spawn(move || {
            let result = job.run(stop, &tx);
            let _ = tx.send(Event::End(result));
        });
        Ok("Job queued. Mining starts when eligible.".into())
    }
    fn spend(&mut self) -> R<String> {
        let amount = self.amount.parse::<u64>().map_err(err)?;
        let needed = amount.checked_add(1000).ok_or("Amount overflow")?;
        let to = parse_hash(&self.to)?;
        if amount == 0 || to == [0; 32] {
            return Err("Invalid destination or zero amount".into());
        }
        let sk = unlock(Path::new(&self.file), self.password.as_bytes())?;
        if hex::encode(address(&sk)?) != self.owner {
            return Err("Wallet changed".into());
        }
        let coins = rpc(self.port, &format!("coins {}", self.owner))?;
        for line in coins.lines().skip(1) {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() == 3
                && fields[1].parse::<u64>().map_err(err)? >= needed
                && fields[2].parse::<u64>().map_err(err)? <= self.height
            {
                let payment = if self.net == qoin_consensus::qtst() {
                    Payment::window(self.tip, &sk, parse_hash(fields[0])?, to, amount, 1000)?
                } else {
                    Payment::issue(&self.net, &sk, parse_hash(fields[0])?, to, amount, 1000)?
                };
                return self.start_job(Some(payment));
            }
        }
        Err("No single mature output covers this amount and fee".into())
    }
    fn names(&mut self, action: &str) -> R<String> {
        let file = Path::new(&self.file);
        let dst = Path::new(&self.backup);
        let pass = self.password.as_bytes();
        if action == "Restore bundle" {
            let (id, name) = qoin_wallet::recover_named(dst, file, pass)?;
            self.owner = hex::encode(id);
            self.handle = name;
            self.registered.clear();
            self.balance.clear();
            return Ok(format!(
                "Restored {}. Check the chain before sharing.",
                self.handle
            ));
        }
        let code = qoin_consensus::name_code(&self.handle)?;
        if action == "Register and mine" {
            let sk = unlock(file, pass)?;
            if hex::encode(address(&sk)?) != self.owner {
                return Err("Open the correct wallet first".into());
            }
            let tx = Payment::register(self.tip, &sk, &self.handle)?;
            drop(sk);
            return self.start_job(Some(tx));
        }
        let owner = rpc(self.port, &format!("resolve {}", self.handle))?;
        let id = parse_hash(&owner)?;
        if action == "Look up" {
            self.to = owner;
            return Ok(format!(
                "{} resolved. Verify the destination lock below before signing.",
                self.handle
            ));
        }
        if owner != self.owner {
            return Err("Open the registered wallet first".into());
        }
        qoin_wallet::backup_named(file, dst, pass, id, code)?;
        Ok(format!(
            "Verified encrypted backup of {} in {}",
            self.handle, self.backup
        ))
    }
    fn wallet(&mut self, action: &str) -> R<String> {
        let (p, b, s) = (
            Path::new(&self.file),
            Path::new(&self.backup),
            self.password.as_bytes(),
        );
        let id = match action {
            "Create" => new(p, s)?,
            "Open" => address(&unlock(p, s)?)?,
            "Back up" => restore(p, b, s)?,
            _ => restore(b, p, s)?,
        };
        self.owner = hex::encode(id);
        self.registered.clear();
        self.balance.clear();
        Ok(format!("{action} succeeded. Password cleared."))
    }
    fn mute(&mut self) {
        if let Some(mut c) = self.player.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    fn export(&mut self, play: bool) -> R<String> {
        let id = self.selected.as_ref().ok_or("No block")?.wave_seed();
        let name = format!("{}.wav", hex::encode(id));
        if play {
            self.mute();
            let mut child = Command::new("aplay")
                .args(["-q", "-"])
                .stdin(std::process::Stdio::piped())
                .spawn()
                .map_err(err)?;
            let stream = child.stdin.take().ok_or("audio pipe")?;
            thread::spawn(move || {
                let _ = write_wav(stream, &id, 300);
            });
            self.player = Some(child);
            Ok("Playing Tape B".into())
        } else {
            let mut f = std::fs::File::create_new(&name).map_err(err)?;
            write_wav(&mut f, &id, 300).map_err(err)?;
            f.sync_all().map_err(err)?;
            Ok(format!("Saved {name}"))
        }
    }
    fn tangle(&self, ui: &mut egui::Ui) {
        let (r, p) = ui.allocate_painter(
            Vec2::new(ui.available_width(), 218.),
            egui::Sense::hover(),
        );
        let rect = r.rect;
        p.rect_filled(rect, 8., PANEL);
        let gold = Color32::from_rgb(255, 194, 74);
        let live = self.live.filter(|_| self.tab == 0);
        let (parent, ms, accepted) = if let Some((_, second, sec, _, instant)) = live {
            (
                self.live_parent.filter(|id| *id != self.net),
                (if second { 150_000 } else { 0 })
                    + sec * 1000
                    + instant.elapsed().as_millis().min(1000) as u32,
                false,
            )
        } else if let Some(b) = &self.selected {
            ((b.h.height > 0).then_some(b.h.prev_block_id), 300_000, true)
        } else {
            p.text(rect.center(), egui::Align2::CENTER_CENTER,
                "FROST TANGLE  /  Awaiting first track",
                egui::FontId::monospace(13.), CYAN);
            return;
        };
        let radius = (rect.width() * 0.16).min(65.);
        let mid = rect.center();
        let left = mid - Vec2::new(rect.width() * 0.24, 0.);
        let right = if parent.is_some() {
            mid + Vec2::new(rect.width() * 0.24, 0.)
        } else {
            mid
        };
        if self.light_pulse && self.online {
            if let Some((_, second, _, solved, _)) = live {
                let hue = if solved { gold } else if second { HEAT } else { CYAN };
                let alpha = light_level(ms);
                for layer in 0..4 {
                    let color = Color32::from_rgba_unmultiplied(
                        hue.r(), hue.g(), hue.b(), alpha / 2,
                    );
                    p.circle_filled(right, radius * (1.16 - layer as f32 * 0.17), color);
                }
            }
        }
        let angle = (ms as f32 / 1000.) * 0.22;
        if let Some(id) = parent {
            frost_solid(&p, left, radius, angle, 12, CYAN);
            let a = left + Vec2::new(radius, 0.);
            let b = right - Vec2::new(radius, 0.);
            let progress = if accepted { 1. } else { (ms as f32 / 4000.).min(1.) };
            p.line_segment([a, b], Stroke::new(1., Color32::from_gray(45)));
            p.line_segment([a, a.lerp(b, progress)], Stroke::new(2., gold));
            p.circle_filled(a.lerp(b, progress), 3., gold);
            p.text(left + Vec2::new(0., 83.), egui::Align2::CENTER_CENTER,
                format!("PARENT {}", short(&hex::encode(id))),
                egui::FontId::monospace(10.), CYAN);
        }
        let closing = ms >= 296_000;
        frost_solid(&p, right, radius, angle, frost_closing_faces(ms),
            if closing { gold } else { CYAN });
        if closing {
            let progress = ((ms - 296_000) as f32 / 4000.).min(1.);
            let a = right + Vec2::new(radius, 0.);
            let b = Pos2::new(rect.right() - 8., a.y);
            p.line_segment([a, a.lerp(b, progress)], Stroke::new(2., gold));
            p.text(right + Vec2::new(0., -83.), egui::Align2::CENTER_CENTER,
                if accepted { "SEALED" } else { "FROSTSYNC / CLOSING" },
                egui::FontId::monospace(11.), gold);
        }
        p.text(right + Vec2::new(0., 83.), egui::Align2::CENTER_CENTER,
            if accepted { "STORED TRACK" } else { "CANDIDATE / NOT ACCEPTED" },
            egui::FontId::monospace(10.), CYAN);
    }

    fn plot(&self, ui: &mut egui::Ui) {
        let (r, p) =
            ui.allocate_painter(Vec2::new(ui.available_width(), 210.), egui::Sense::hover());
        let rect = r.rect;
        p.rect_filled(rect, 8., PANEL);
        let width = rect.width();
        for i in 1..20 {
            let x = rect.left() + width * i as f32 / 20.;
            p.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(1., Color32::from_gray(24)),
            );
        }
        let (id, dt) =
            if let Some((seed, second, sec, _, instant)) = self.live.filter(|_| self.tab == 0) {
                (
                    seed,
                    (if second { 150000 } else { 0 })
                        + sec * 1000
                        + instant.elapsed().as_millis().min(999) as u32,
                )
            } else if let Some(b) = &self.selected {
                let dt = (SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
                    % 300000) as u32;
                (b.wave_seed(), dt)
            } else {
                p.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Start a round to see the live stereo waveform",
                    egui::FontId::monospace(16.),
                    CYAN,
                );
                return;
            };
        let track = TrackWave::new(&id);
        let (left_hz, right_hz) = track.frequencies(dt / 1000);
        let mut prior = None;
        for (i, v) in id.iter().enumerate() {
            let pt = Pos2::new(
                rect.left() + width * (i as f32 + 0.5) / 32.,
                rect.center().y + (*v as f32 - 128.) * 0.65,
            );
            if let Some(q) = prior {
                p.line_segment([q, pt], Stroke::new(1., Color32::from_rgb(0, 77, 92)));
            }
            prior = Some(pt);
            p.circle_filled(
                pt,
                if i == self.hashes as usize % 32 {
                    4.
                } else {
                    2.
                },
                if i == self.hashes as usize % 32 {
                    HEAT
                } else {
                    CYAN
                },
            );
        }
        for (channel, color) in [(0usize, CYAN), (1usize, HEAT)] {
            let points = (0..960u32)
                .map(|i| {
                    let val = track.frame((dt * 48).min(14399040) + i)[channel];
                    Pos2::new(
                        rect.left() + width * i as f32 / 960.,
                        rect.center().y + val as f32 / 360.,
                    )
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(1.5, color)));
        }
        p.text(
            rect.left_top() + Vec2::splat(10.),
            egui::Align2::LEFT_TOP,
            format!(
                "STEREO    {} Hz    {:.3} Hz    ·    {} / 300 s",
                left_hz / 1000000000,
                right_hz as f64 / 1e9,
                dt / 1000
            ),
            egui::FontId::monospace(14.),
            CYAN,
        );
    }
    fn tick(&mut self) {
        if let Some(rx) = &self.rx {
            self.seconds = self.start.elapsed().as_secs_f64();
            while let Ok(event) = rx.try_recv() {
                match event {
                    Event::Template(parent) => self.live_parent = Some(parent),
                    Event::Phase(seed, second, sec, solved) => {
                        self.live = Some((seed, second, sec, solved, Instant::now()));
                        self.notice = if second && solved {
                            "Proof found. Finishing the waveform before settlement."
                        } else if second {
                            "Searching for the RandomX nonce."
                        } else {
                            "Writing the reward commitment from stereo PCM."
                        }
                        .into();
                    }
                    Event::Reveal(n) => self.notice = format!("FrostSync • candidate {n:016X} • awaiting validation"),
                    Event::Hash => self.hashes += 1,
                    Event::Accepted(line) => {
                        self.accepted += 1;
                        self.notice = line.chars().take(98).collect()
                    }
                    Event::End(res) => {
                        self.live = None;
                        self.live_parent = None;
                        if matches!(&res,Err(s) if s.starts_with("Rejected")) {
                            self.rejected += 1
                        }
                        self.notice = res.unwrap_or_else(err);
                        self.rx = None;
                        self.last = Instant::now() - Duration::from_secs(2);
                        break;
                    }
                }
            }
        }
        if self.last.elapsed() > Duration::from_millis(900) {
            self.online = match self.refresh() {
                Ok(()) => true,
                Err(e) => {
                    self.notice = e;
                    false
                }
            };
        }
    }
}
impl eframe::App for Desk {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.tick();
        self.render(ctx);
    }
}
impl Desk {
    fn render(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(33));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK).inner_margin(22)).show(ctx,|ui|{
 ui.spacing_mut().item_spacing=Vec2::new(12.,10.);
 ui.horizontal(|ui|{
 ui.label(RichText::new("FINUX   /   QOIN").strong().size(26.).color(CYAN));
 ui.label(RichText::new(if self.net==qoin_consensus::qtst(){"QTST    ZERO VALUE"}else{"QDEV    ZERO VALUE"}).strong().color(HEAT));
 ui.label(if self.online{"Connected"}else{"Offline · last known state"});
 });
 ui.separator();
 ui.horizontal(|ui|{
 for(i,name) in ["FrostWeaver","My.Qoin","IceLynx"].iter().enumerate(){ui.selectable_value(&mut self.tab,i,RichText::new(*name).size(19.));}
 });
 ui.add_space(6.);
 egui::ScrollArea::vertical().show(ui,|ui|{
 ui.horizontal_wrapped(|ui|{
 ui.monospace(format!("HEIGHT  {}    CHAIN ISSUED  {}    LOCAL  {}    PEER  {}  {}",self.height.checked_sub(1).map_or("—".into(),|v|v.to_string()),self.issued,self.port,self.peer,self.peer_info));
 if ui.button("Relay to peer").clicked(){self.notice=self.relay().unwrap_or_else(err)}
 });
 if self.online && self.net==qoin_consensus::qtst(){
 if let Some((_,second,sec,solved,_))=self.live {
 let elapsed=sec+if second{150}else{0};
 let left=300-elapsed;
 ui.colored_label(if second{HEAT}else{CYAN},format!("{}    •    {:02}:{:02} to settlement    •    {}",if second{"B   SOLVE"}else{"A   WRITE"},left/60,left%60,if solved{"Proof found"}else{"Reward pending"}));
 ui.add(egui::ProgressBar::new(elapsed as f32/300.).fill(if second{HEAT}else{CYAN}));
 }else{
 ui.colored_label(CYAN,"QTST v4     •     A   Mix  02:30     /     B   Master  02:30     •     FrostSync 40 Hz");
 }
 }
 ui.colored_label(CYAN,&self.notice);
 if self.tab!=1{self.tangle(ui);self.plot(ui)}
 match self.tab{
 0=>{
 ui.horizontal_wrapped(|ui|{
 ui.checkbox(&mut self.light_pulse,"Soft light pulse")
     .on_hover_text("Slow six-second glow during a live round. Cyan for writing, orange for solving and gold for a pending proof.");
 ui.label("Payout lock");ui.monospace(if self.owner.is_empty(){"Open My.Qoin first"}else{&self.owner});
 });
 ui.label(&self.balance);
 ui.horizontal_wrapped(|ui|{
 ui.label("Blocks");ui.add(egui::DragValue::new(&mut self.count).range(1..=128));
 ui.add(egui::Slider::new(&mut self.delay,0..=2000).text("ms rest per hash"));
 ui.add(egui::Slider::new(&mut self.limit,50..=95).text("°C stop"));
 });
 ui.label(temperature().map_or("No thermal sensor detected. Automatic thermal stop unavailable.".into(),|v|format!("Hottest thermal zone {v} °C")));
 ui.horizontal(|ui|{
 if ui.add_enabled(self.rx.is_none()&&self.online&&!self.owner.is_empty(),egui::Button::new(RichText::new("Start mining").color(CYAN))).clicked(){self.notice=self.start_job(None).unwrap_or_else(err)}
 if ui.add_enabled(self.rx.is_some(),egui::Button::new("Stop")).clicked(){self.stop.store(true,Ordering::Relaxed)}
 ui.colored_label(HEAT,format!("{} hashes    {:.2} H/s    {} accepted    {} rejected",self.hashes,self.hashes as f64/self.seconds.max(0.001),self.accepted,self.rejected));
 });
 ui.label("RandomX v2   /   CPU light mode   /   one worker");
 }
 1=>{
 ui.label("Running Frost-Qore or IceLynx, relaying blocks or hosting Soundforms earns nothing. No balance, privileges or future rewards. Only accepted mining earns the normal reward.");
 if ui.button("Import FrostMint backup").clicked(){
 self.notice=std::env::current_exe().and_then(|exe|std::process::Command::new("python3").arg(exe.with_file_name("qoinlocker-ui.py")).arg("--import").spawn()).map(|_|"Review your backup in My.Qoin RC".to_string()).unwrap_or_else(|e|e.to_string());
 }
 ui.label("Local encrypted wallet files. Use a fresh filename to create or restore.");
 ui.horizontal(|ui|{ui.label("Wallet");ui.text_edit_singleline(&mut self.file);ui.label("Backup");ui.text_edit_singleline(&mut self.backup);});
 ui.horizontal(|ui|{
 ui.label("Password");ui.add(egui::TextEdit::singleline(&mut *self.password).password(true).hint_text("12+ bytes"));
 for action in ["Create","Open","Back up","Restore"]{
 if ui.add_enabled(self.rx.is_none(),egui::Button::new(action)).clicked(){self.notice=self.wallet(action).unwrap_or_else(err);self.password.zeroize();}
 }
 });
 ui.separator();
 if self.net==qoin_consensus::qtst(){
 ui.colored_label(CYAN,"My.Qoin   /   Private QTST registry");
 ui.horizontal_wrapped(|ui|{
 ui.label("Handle");ui.add(egui::TextEdit::singleline(&mut self.handle).hint_text("name.qoin.me").char_limit(40));
 if self.online && !self.registered.is_empty() && self.registered!="-" && ui.button(format!("Use {}",self.registered)).clicked(){self.handle=self.registered.clone();}
 });
 ui.small("Registration publishes your name and public key. One name per wallet. Relay after mining.");
 ui.horizontal_wrapped(|ui|{
 for action in ["Register and mine","Look up","Back up bundle","Restore bundle"]{
 if ui.add_enabled(self.rx.is_none()&&(self.online||action=="Restore bundle"),egui::Button::new(action)).clicked(){self.notice=self.names(action).unwrap_or_else(err);self.password.zeroize();}
 }
 });
 ui.small("Bundle uses the Backup path above. Restore to a new Wallet path. Look up fills the destination.");
 ui.separator();
 }
 ui.label("Receive lock · test only");ui.monospace(&self.owner);
 if ui.button("Copy receive lock").clicked(){ctx.copy_text(self.owner.clone())}
 ui.label(&self.balance);
 ui.separator();
 ui.label("Send from one unlocked output. Enter your password above to sign.");
 if self.net==qoin_consensus::qtst(){
 ui.colored_label(CYAN,format!("ML-DSA-87   •   Sign now for heights {} through {}   •   Anchor {}",self.height,self.height.saturating_add(2),short(&hex::encode(self.tip))));
 ui.small("If this block leaves the chain or the window expires, check the balance before signing again.");
 }
 ui.label("Destination lock");ui.add(egui::TextEdit::singleline(&mut self.to).desired_width(f32::INFINITY));
 ui.horizontal(|ui|{
 ui.label("Atoms");ui.text_edit_singleline(&mut self.amount);
 ui.label(format!("{} QOIN  +  0.00001000 fee",self.amount.parse().map_or("Invalid".into(),display)));
 if ui.add_enabled(self.rx.is_none()&&self.online,egui::Button::new("Sign and mine")).clicked(){self.notice=self.spend().unwrap_or_else(err);self.password.zeroize();}
 });
 ui.colored_label(HEAT,"Amounts, locks, inputs, signatures and spending keys’ public components are visible on this chain.");
 }
 _=>{
 ui.horizontal(|ui|{
 ui.checkbox(&mut self.follow,"Follow tip");
 if ui.add_enabled(!self.follow,egui::DragValue::new(&mut self.viewed).range(0..=self.height.saturating_sub(1))).changed(){self.last=Instant::now()-Duration::from_secs(2)}
 if ui.button("Export WAV").clicked(){self.notice=self.export(false).unwrap_or_else(err)}
 if ui.button("Play").clicked(){self.notice=self.export(true).unwrap_or_else(err)}
 if ui.button("Mute").clicked(){self.mute()}
 });
 if let Some(b)=&self.selected{
 ui.monospace(format!("TAPE A   {}\nTAPE B   {}\nPAYOUT   {}   TARGET   {:08x}   WORK   {}   NONCE   {}",hex::encode(b.h.block_id()),self.tape,display(b.payout),b.h.compact_target_u64,qoin_consensus::work(b.h.compact_target_u64).unwrap_or_default(),b.h.nonce));
 if let Some(t)=&b.tx{ui.colored_label(CYAN,format!("TX   {}   {} QOIN",hex::encode(t.id(&self.net)),display(t.amount)));}else{ui.label("Coinbase only");}
 ui.collapsing("Serialized Tape A header",|ui|{ui.monospace(hex::encode(b.h.to_bytes()));});
 }
 }
 }
 ui.separator();
 ui.small(format!("WAVEnote V2    /    Network {}    /    {} stored best-chain blocks    /    Zero value",short(&hex::encode(self.net)),self.height));
 });
 });
    }
}
fn main() -> eframe::Result<()> {
    let mut args = env::args().skip(1);
    let port = args.next().and_then(|a| a.parse().ok()).unwrap_or(38471);
    let peer = args.next().and_then(|a| a.parse().ok()).unwrap_or(38472);
    let options = eframe::NativeOptions {
        renderer: if env::var_os("QOIN_GL").is_some() {
            eframe::Renderer::Glow
        } else {
            eframe::Renderer::Wgpu
        },
        viewport: egui::ViewportBuilder::default().with_inner_size([980., 735.]),
        ..Default::default()
    };
    eframe::run_native(
        "My.Qoin · WAVEnote V2",
        options,
        Box::new(move |cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.selection.bg_fill = Color32::from_rgb(8, 70, 86);
            visuals.widgets.inactive.bg_fill = PANEL;
            cc.egui_ctx.set_visuals(visuals);
            cc.egui_ctx.set_zoom_factor(1.12);
            let mut desk = Desk::init(port, peer);
            desk.tab = 1;
            Ok(Box::new(desk))
        }),
    )
}

#[test]
fn draw_all_tabs_headlessly() {
    let ctx = egui::Context::default();
    let mut d = Desk::init(38471, 38472);
    if std::env::var_os("QDEV_REPLAY_UI").is_some() {
        d.refresh().unwrap();
        assert!(d.selected.is_some());
        assert_eq!(d.peer_info, "Matching tip");
    }
    for tab in 0..3 {
        d.tab = tab;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(980., 735.))),
            ..Default::default()
        };
        let frame = ctx.run(raw, |c| d.render(c));
        assert!(!ctx
            .tessellate(frame.shapes, frame.pixels_per_point)
            .is_empty());
    }
}

#[test]
fn render_round_before_first_block() {
    let ctx = egui::Context::default();
    let mut desk = Desk::init(38471, 38472);
    desk.net = qoin_consensus::qtst();
    desk.online = true;
    for (part_b, sec, solved) in [
        (false, 0, false),
        (false, 149, false),
        (true, 0, false),
        (true, 149, true),
    ] {
        desk.light_pulse = true;
        desk.live = Some(([55; 32], part_b, sec, solved, Instant::now()));
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(980., 735.))),
            ..Default::default()
        };
        let frame = ctx.run(raw, |c| desk.render(c));
        assert!(
            frame
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape,egui::Shape::Path(p) if p.points.len()==960))
                .count()
                >= 2
        );
        assert!(desk.selected.is_none());
        assert_eq!(desk.accepted, 0);
    }
}
