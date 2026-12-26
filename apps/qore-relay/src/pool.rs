//! Every message this node holds, until it expires. Kept as one file each, so
//! a restart loses nothing. Phones and peers read it in arrival order.
use crate::message::{Hash, Message, Refusal};
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::PathBuf,
};

pub const MAX_BYTES: usize = 512 * 1024 * 1024;

/// What a phone needs to spot its own messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub seq: u64,
    pub id: Hash,
    pub expires: u32,
    pub one_time: [u8; 32],
    pub tag: u8,
    pub size: u32,
}
impl Header {
    pub const LEN: usize = 8 + 32 + 4 + 32 + 1 + 4;
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(Self::LEN);
        b.extend(self.seq.to_le_bytes());
        b.extend(self.id);
        b.extend(self.expires.to_le_bytes());
        b.extend(self.one_time);
        b.push(self.tag);
        b.extend(self.size.to_le_bytes());
        b
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    New(u64),
    Known,
    Refused(Refusal),
    Full,
}

pub struct Pool {
    dir: PathBuf,
    limit: usize,
    /// Changes when the store is wiped, so phones know their place is gone.
    pub epoch: u64,
    next: u64,
    bytes: usize,
    order: BTreeMap<u64, Header>,
    seqs: HashMap<Hash, u64>,
}

impl Pool {
    pub fn open(dir: impl Into<PathBuf>, limit: usize, now: u64) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let mark = dir.join("epoch");
        let epoch = match fs::read(&mark).ok().and_then(|b| b.try_into().ok()) {
            Some(b) => u64::from_le_bytes(b),
            None => {
                let e = crate::node::random_u64();
                fs::write(&mark, e.to_le_bytes())?;
                e
            }
        };
        let mut pool = Self { dir, limit, epoch, next: 1, bytes: 0, order: BTreeMap::new(), seqs: HashMap::new() };
        for entry in fs::read_dir(&pool.dir)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
            let Some(seq) = name.strip_suffix(".msg").and_then(|n| u64::from_str_radix(n, 16).ok()) else { continue };
            // A half-written or out-of-date file is dropped, never served.
            match Message::parse(&fs::read(&path)?).filter(|m| m.check(now).is_ok()) {
                Some(m) => pool.index(seq, &m),
                None => fs::remove_file(&path)?,
            }
        }
        // Skipping ahead by the clock keeps numbers rising even if every message had expired.
        pool.next = pool.order.keys().last().map_or(0, |s| *s).max(now << 20) + 1;
        Ok(pool)
    }

    fn path(&self, seq: u64) -> PathBuf {
        self.dir.join(format!("{seq:016x}.msg"))
    }
    fn index(&mut self, seq: u64, m: &Message) {
        let id = m.id();
        self.bytes += m.payload.len();
        self.seqs.insert(id, seq);
        self.order.insert(seq, Header { seq, id, expires: m.expires, one_time: m.one_time, tag: m.tag, size: m.payload.len() as u32 });
    }

    pub fn add(&mut self, m: &Message, now: u64) -> io::Result<Added> {
        if self.seqs.contains_key(&m.id()) {
            return Ok(Added::Known);
        }
        if let Err(e) = m.check(now) {
            return Ok(Added::Refused(e));
        }
        if self.bytes + m.payload.len() > self.limit {
            self.expire(now);
            if self.bytes + m.payload.len() > self.limit {
                return Ok(Added::Full);
            }
        }
        let seq = self.next;
        fs::write(self.path(seq), m.bytes())?;
        self.next += 1;
        self.index(seq, m);
        Ok(Added::New(seq))
    }

    pub fn expire(&mut self, now: u64) {
        let dead: Vec<u64> = self.order.values().filter(|h| h.expires as u64 <= now).map(|h| h.seq).collect();
        for seq in dead {
            if let Some(h) = self.order.remove(&seq) {
                self.seqs.remove(&h.id);
                self.bytes -= h.size as usize;
                let _ = fs::remove_file(self.path(seq));
            }
        }
    }

    /// The number of the newest message handed out so far.
    pub fn head(&self) -> u64 {
        self.next - 1
    }
    pub fn len(&self) -> usize {
        self.order.len()
    }
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
    pub fn header(&self, seq: u64) -> Option<&Header> {
        self.order.get(&seq)
    }
    pub fn knows(&self, id: &Hash) -> bool {
        self.seqs.contains_key(id)
    }
    pub fn after(&self, seq: u64, max: usize, now: u64) -> Vec<Header> {
        self.order.range(seq.saturating_add(1)..).map(|(_, h)| h).filter(|h| h.expires as u64 > now).take(max).cloned().collect()
    }
    pub fn get(&self, id: &Hash, now: u64) -> Option<Vec<u8>> {
        let h = self.order.get(self.seqs.get(id)?)?;
        (h.expires as u64 > now).then(|| fs::read(self.path(h.seq)).ok()).flatten()
    }
}
