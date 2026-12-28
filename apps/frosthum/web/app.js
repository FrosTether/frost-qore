import * as S from './sine4.js';
import * as T from './tones.js';
import * as M from './miner.js';
import * as D from './drive.js';
import * as V from './device.js';
import { Trip, sigil } from './trip.js';

const $ = (id) => document.getElementById(id);
const fmt = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
const LISTEN_NEEDED = 300;
const BEAT_EVERY = 10;

const state = {
  config: { listen_seconds: LISTEN_NEEDED, network: 'test chain' },
  server: false,
  blocks: [],
  current: null,      // index into blocks
  started: 0,         // ctx time when the track started at offset 0
  playing: false,
  address: localStorage.getItem('mqoin.address') || null,
  tone: Number(localStorage.getItem('mqoin.tone') ?? 6), // index into S.SOLFEGGIO; 6 is 741 Hz
  session: null,
  listened: 0,        // seconds counted locally (mirrors the server count)
  lastTick: 0,
  upload: null,       // {audio, plan}
};

let ctx, master, voice, bedVoice;
function audio() {
  if (!ctx) {
    ctx = new AudioContext();
    master = ctx.createGain();
    master.gain.value = Number($('vol').value);
    master.connect(ctx.destination);
    voice = new T.BlockVoice(ctx, master);
    bedVoice = new T.BlockVoice(ctx, master);
  }
  if (ctx.state === 'suspended') ctx.resume();
  return ctx;
}

async function api(path, body) {
  const res = await fetch(path, body === undefined ? {} : {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `server said ${res.status}`);
  return data;
}

// ---------- blocks ----------
async function loadBlocks() {
  try {
    state.config = await api('/api/config');
    state.server = true;
    const { blocks } = await api('/api/blocks?n=12');
    state.blocks = blocks;
  } catch {
    state.server = false;
    state.blocks = T.demoBlocks(12);
  }
  const demo = state.blocks.some((b) => b.demo);
  $('net').textContent = `${state.config.network || 'test chain'} · zero value${demo ? ' · demo blocks' : ''}`;
  $('srv').textContent = state.server
    ? (state.config.mode === 'chain' ? 'Rewards are paid on the test chain.' : 'Rewards are recorded in the test ledger until the payer wallet is connected.')
    : 'No mQoin server found, so rewards are off and the blocks are demo blocks.';
  renderBlocks();
  $('play').disabled = false;
  $('gate-box').hidden = !state.config.gateway;
  if (state.config.gateway) $('gate-addr').textContent = `${location.hostname}:${state.config.gateway}`;
}

function renderBlocks() {
  const list = $('blocks');
  list.replaceChildren();
  state.blocks.forEach((b, i) => {
    const p = T.plan(b, state.blocks[i - 1]);
    const li = document.createElement('li');
    li.className = 'card' + (i === state.current ? ' on' : '');
    const btn = document.createElement('button');
    btn.textContent = i === state.current && state.playing ? '❚❚' : '▶';
    btn.setAttribute('aria-label', `Play block ${b.height}`);
    btn.onclick = () => (i === state.current && state.playing ? pause() : playBlock(i, 0));
    const meta = document.createElement('div');
    const title = document.createElement('p');
    title.className = 'card-title';
    title.textContent = p.title;
    const sub = document.createElement('p');
    sub.className = 'card-sub';
    sub.textContent = `${b.hash.slice(0, 16)}…  ·  links in at ${p.intro.carrier} Hz, out at ${p.outro.carrier} Hz${b.tone ? `  ·  minted under ${b.tone} Hz` : ''}`;
    meta.append(title, sub);
    const sg = document.createElement('canvas');
    sg.className = 'sigil';
    sg.setAttribute('aria-hidden', 'true');
    li.append(btn, sg, meta);
    list.append(li);
    requestAnimationFrame(() => sigil(sg, b.hash));
  });
}

function playBlock(i, offset) {
  audio();
  stopUpload();
  state.current = i;
  const b = state.blocks[i];
  const p = T.plan(b, state.blocks[i - 1]);
  state.plan = p;
  state.started = ctx.currentTime - offset;
  voice.play(p, offset, 0.5);
  state.playing = true;
  $('track-title').textContent = p.title;
  $('play').textContent = 'Pause';
  renderBlocks();
  startListening();
}

function pause() {
  if (!state.playing) return;
  if (state.upload) state.upload.audio.pause();
  voice?.stop(); bedVoice?.stop();
  state.playing = false;
  state.pausedAt = ctx ? ctx.currentTime - state.started : 0;
  $('play').textContent = 'Play';
  renderBlocks();
}

$('play').onclick = () => {
  if (state.playing) return pause();
  if (state.upload) return resumeUpload();
  if (state.current === null) return playBlock(state.blocks.length - 1, 0);
  playBlock(state.current, state.pausedAt || 0);
};
$('vol').oninput = (e) => { if (master) master.gain.value = Number(e.target.value); };

// ---------- uploads (stay local) ----------
const uploads = [];
$('upload').onchange = (e) => {
  for (const f of e.target.files) uploads.push({ name: f.name, url: URL.createObjectURL(f) });
  renderUploads();
  e.target.value = '';
};
function renderUploads() {
  const list = $('uploads');
  list.replaceChildren();
  uploads.forEach((u, i) => {
    const li = document.createElement('li');
    li.className = 'card';
    const btn = document.createElement('button');
    btn.textContent = '▶';
    btn.setAttribute('aria-label', `Play ${u.name}`);
    btn.onclick = () => playUpload(i);
    const t = document.createElement('p');
    t.className = 'card-title';
    t.textContent = u.name;
    li.append(btn, t);
    list.append(li);
  });
}
function playUpload(i) {
  audio();
  pause();
  stopUpload();
  const u = uploads[i];
  const el = new Audio(u.url);
  const src = ctx.createMediaElementSource(el);
  src.connect(master);
  const tip = state.blocks[state.blocks.length - 1];
  const p = T.plan(tip, state.blocks[state.blocks.length - 2]);
  state.plan = p;
  state.upload = { audio: el, plan: p };
  el.onended = () => { stopUpload(); pause(); };
  resumeUpload();
  $('track-title').textContent = `${u.name} over ${p.body.carrier} Hz`;
}
function resumeUpload() {
  const u = state.upload;
  u.audio.play();
  state.started = ctx.currentTime - T.LINK_SECONDS - 1; // sit in the body section
  bedVoice.play(u.plan, T.LINK_SECONDS + 1, Number($('bed').value) * 2);
  state.playing = true;
  $('play').textContent = 'Pause';
  startListening();
}
function stopUpload() {
  if (!state.upload) return;
  state.upload.audio.pause();
  bedVoice?.stop();
  state.upload = null;
}
$('bed').oninput = (e) => { if (state.upload && state.playing) bedVoice.setLevel(Number(e.target.value) * 2); };

// ---------- scope and clock ----------
const scope = $('scope'), g = scope.getContext('2d');
const trip = new Trip($('trip'));
$('trip-on').onclick = () => { $('trip-box').hidden = false; trip.on = true; trip.fit(); };
$('trip-off').onclick = () => { $('trip-box').hidden = true; trip.on = false; };
addEventListener('keydown', (e) => { if (e.key === 'Escape' && trip.on) $('trip-off').click(); });
function frame() {
  requestAnimationFrame(frame);
  const w = scope.width, h = scope.height;
  g.clearRect(0, 0, w, h);
  let t = state.playing && ctx ? ctx.currentTime - state.started : state.pausedAt || 0;
  if (state.upload) t = T.LINK_SECONDS + 1;
  const now = state.plan ? T.at(state.plan, Math.min(t, T.TRACK_SECONDS - 0.01)) : null;
  if (now) {
    $('ear-l').textContent = `${now.left} Hz`;
    $('ear-r').textContent = `${+(now.right).toFixed(2)} Hz`;
    $('ear-d').textContent = `${now.beat} Hz`;
    $('ear-s').textContent = now.section;
  }
  if (!state.upload) $('time').textContent = `${fmt(Math.max(0, t))} / ${fmt(T.TRACK_SECONDS)}`;
  if (trip.on) {
    trip.frame(now, ctx ? ctx.currentTime : performance.now() / 1000, state.playing ? 1 : 0.35);
    $('trip-label').textContent = now ? `${now.left} Hz · ${+now.right.toFixed(2)} Hz · ${now.beat} Hz beat` : 'Press play';
  }
  // draw both ears as slowed-down sines and their beat envelope
  const phase = (ctx ? ctx.currentTime : performance.now() / 1000);
  const draw = (freq, color, y0) => {
    g.strokeStyle = color; g.lineWidth = 2; g.beginPath();
    for (let x = 0; x <= w; x += 2) {
      const y = y0 + Math.sin((x / w) * freq / 40 * Math.PI * 2 + phase * 2) * h * 0.18;
      x ? g.lineTo(x, y) : g.moveTo(x, y);
    }
    g.stroke();
  };
  if (now && state.playing) {
    draw(now.left, '#3de7fa', h * 0.3);
    draw(now.right, '#ffc178', h * 0.7);
    const env = 0.5 + 0.5 * Math.cos(phase * Math.PI * 2 * Math.min(now.beat, 12) / 4);
    g.fillStyle = `rgba(190, 140, 255, ${0.08 + 0.25 * env})`;
    g.fillRect(0, h * 0.47, w, h * 0.06);
  } else {
    g.strokeStyle = '#293340'; g.beginPath(); g.moveTo(0, h / 2); g.lineTo(w, h / 2); g.stroke();
  }
  // advance to the next block, so the tangle plays straight through
  if (state.playing && !state.upload && t >= T.TRACK_SECONDS && state.current !== null) {
    if (state.current + 1 < state.blocks.length) playBlock(state.current + 1, T.LINK_SECONDS);
    else refreshThenContinue();
  }
}
let refreshing = false;
async function refreshThenContinue() {
  if (refreshing) return;
  refreshing = true;
  const tipHash = state.blocks[state.blocks.length - 1].hash;
  await loadBlocks();
  refreshing = false;
  const i = state.blocks.findIndex((b) => b.hash === tipHash);
  if (i >= 0 && i + 1 < state.blocks.length) playBlock(i + 1, T.LINK_SECONDS);
  else pause(); // no newer block yet
}
requestAnimationFrame(frame);

// ---------- listening rewards ----------
async function startListening() {
  if (!state.address || !state.server || state.session) return;
  try {
    const s = await api('/api/listen/start', { address: state.address });
    state.session = s.session;
    state.listened = s.listened || 0;
  } catch (e) {
    $('reward-text').textContent = e.message;
  }
}
setInterval(async () => {
  const visible = document.visibilityState === 'visible';
  if (!state.playing || !visible) return;
  if (!state.server || !state.session) {
    state.listened += BEAT_EVERY;
    return showReward();
  }
  try {
    const r = await api('/api/listen/beat', { session: state.session, block: state.plan?.hash || '', tone: S.SOLFEGGIO[state.tone] });
    state.listened = r.listened;
  } catch (e) {
    state.session = null;
    $('reward-text').textContent = e.message;
  }
  showReward();
  loadRewards();
}, BEAT_EVERY * 1000);

function showReward() {
  const need = state.config.listen_seconds || LISTEN_NEEDED;
  const done = state.listened % need; // time into the current 5-minute block
  $('bar-fill').style.width = `${(100 * done) / need}%`;
  if (!state.address) $('reward-text').textContent = 'Make or open a wallet below to mine while you listen.';
  else if (!state.server) $('reward-text').textContent = 'Mining needs the mQoin server, so nothing is minted here.';
  else if (!state.playing) $('reward-text').textContent = 'Press play. Shares mined to this wallet only count while it is listening.';
  else $('reward-text').textContent = `Listening for ${fmt(done)} of this block. Shares mined to this wallet count now, and your cut depends on how many others are listening.`;
}
let rewardsAt = 0;
async function loadRewards() {
  if (!state.server || !state.address || Date.now() - rewardsAt < 20000) return;
  rewardsAt = Date.now();
  try {
    const { earned, balance, note } = await api(`/api/rewards?address=${state.address}`);
    $('balance').textContent = balance ? `On the test chain: ${balance.available} FQN ready, ${balance.immature} FQN still maturing.` : (note || '');
    const ul = $('rewards');
    ul.replaceChildren(...earned.slice(-5).reverse().map((r) => {
      const li = document.createElement('li');
      li.textContent = `Block ${r.height}: ${r.amount} FQN${r.tone ? ` · minted under ${r.tone} Hz` : ''}`;
      return li;
    }));
  } catch { /* the list is optional */ }
}

// ---------- wallet ----------
// Nothing secret is stored. The seed lives only in memory while it is needed,
// the 25 words are shown once, and only the locked key sound can be saved.
let draft = null;  // {seed, phrase}: a new wallet before it is locked
let locked = null; // the 52 locked bytes the key sound carries, for backups
let opened = null; // decoded locked bytes waiting for the phrase
let secret = null; // {phrase, locked, address} while the wallet is open, for a Drive backup
const say = (t) => { $('wallet-msg').textContent = t; };
function wavUrl(kind, body) {
  return URL.createObjectURL(new Blob([S.toWav(S.render(kind, body))], { type: 'audio/wav' }));
}
function showWallet() {
  const have = !!state.address;
  $('wallet-none').hidden = have || !!draft;
  $('phrase-box').hidden = !draft;
  $('wallet-have').hidden = !have;
  if (have) {
    $('addr').textContent = state.address;
    $('addr-tone').textContent = `Made under ${S.SOLFEGGIO[state.tone]} Hz`;
    $('dl-addr').href = wavUrl('address', addressBody());
    sigil($('addr-sigil'), state.address);
    showName(state.address);
  }
  $('keybox').hidden = !locked;
  $('device-box').hidden = !V.supported() || !secret;
  const kept = V.record();
  $('device-open-none').hidden = !kept;
  $('device-open2').hidden = !(kept && have && !secret && kept.address === state.address);
  if (locked) $('dl-key').href = wavUrl('key', locked);
  $('forget-text').textContent = have && !locked
    ? 'To make a backup again, open your key sound or song with your 25 words.' : '';
  showReward();
  loadRewards();
}
// The address's qoin.me name, if it registered one on the chain.
async function showName(address) {
  const el = $('addr-name');
  el.hidden = true;
  if (!state.server) return;
  try {
    const { name } = await api(`/api/name?address=${address}`);
    if (name && address === state.address) { el.textContent = name; el.hidden = false; }
  } catch { /* names are optional */ }
}
const addressBody = () => Uint8Array.from([state.tone, ...S.unhex(state.address)]);
function setAddress(a, tone = state.tone) {
  state.address = a;
  state.tone = tone;
  state.session = null;
  if (a) { localStorage.setItem('mqoin.address', a); localStorage.setItem('mqoin.tone', String(tone)); }
  else { localStorage.removeItem('mqoin.address'); localStorage.removeItem('mqoin.tone'); }
  showWallet();
  if (a && state.playing) startListening();
}
function renderTones() {
  const box = $('tones');
  box.replaceChildren(...S.SOLFEGGIO.map((hz, i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = `${hz} Hz`;
    b.setAttribute('role', 'radio');
    b.setAttribute('aria-checked', String(draft?.tone === i));
    b.onclick = () => {
      draft.tone = i;
      renderTones();
      lockReady();
      audio();
      const o = ctx.createOscillator(), gn = ctx.createGain();
      o.frequency.value = hz; gn.gain.value = 0.12;
      gn.gain.setTargetAtTime(0, ctx.currentTime + 0.6, 0.15);
      o.connect(gn).connect(ctx.destination); o.start(); o.stop(ctx.currentTime + 1.5);
    };
    return b;
  }));
}
const lockReady = () => { $('lock').disabled = !(draft && $('wrote').checked && draft.tone !== undefined); };
$('make').onclick = () => {
  draft = { seed: S.newSeed(), phrase: S.newPhrase(), tone: undefined };
  $('phrase').textContent = draft.phrase;
  $('wrote').checked = false;
  $('lock').disabled = true;
  renderTones();
  say('');
  showWallet();
};
$('wrote').onchange = lockReady;
$('lock').onclick = async () => {
  $('lock').disabled = true;
  say('Locking your key with your 25 words…');
  try {
    const body = await S.lockSeed(draft.seed, draft.phrase, draft.tone);
    // read the sound back and unlock it before showing it, so a bad render can never cost a key
    const [L] = S.render('key', body);
    const back = await S.unlockSeed(S.decode('key', L), draft.phrase);
    if (S.hex(back) !== S.hex(draft.seed)) throw new Error('the key sound failed its own check');
    const { address } = S.walletFromSeed(draft.seed);
    const phraseKept = draft.phrase, toneKept = draft.tone;
    draft.seed.fill(0); back.fill(0);
    draft = null;
    $('phrase').textContent = '';
    locked = body;
    secret = { phrase: phraseKept, locked: body, address };
    say(`Your wallet is ready, made under ${S.SOLFEGGIO[toneKept]} Hz. Save the key sound or a song backup now.`);
    setAddress(address, toneKept);
  } catch (e) {
    say(e.message);
    $('lock').disabled = false;
  }
};

async function samplesOf(file) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (String.fromCharCode(...bytes.slice(0, 4)) === 'RIFF') return S.fromWav(bytes);
  const off = new OfflineAudioContext(2, 1, S.RATE);
  const buf = await off.decodeAudioData(bytes.buffer);
  return { samples: buf.getChannelData(0), rate: buf.sampleRate, buffer: buf };
}
$('open').onchange = async (e) => {
  const f = e.target.files[0];
  e.target.value = '';
  if (!f) return;
  say('Looking for your wallet in that sound…');
  try {
    const { samples, rate } = await samplesOf(f);
    opened = S.decode('key', samples, rate);
    $('unlock-box').hidden = false;
    $('unlock-phrase').value = '';
    $('unlock-phrase').focus();
    say('Found it. Type your 25 words to unlock it.');
  } catch (err) {
    say(err.message);
  }
};
$('unlock').onclick = async () => {
  if (!opened) return;
  $('unlock').disabled = true;
  say('Unlocking…');
  try {
    const phrase = S.normalizePhrase($('unlock-phrase').value);
    const seed = await S.unlockSeed(opened, phrase);
    const { address } = S.walletFromSeed(seed);
    seed.fill(0);
    locked = opened;
    secret = { phrase, locked, address };
    opened = null;
    $('unlock-phrase').value = '';
    $('unlock-box').hidden = true;
    say('Unlocked.');
    setAddress(address, locked[0]);
  } catch (err) {
    say(err.message);
  } finally {
    $('unlock').disabled = false;
  }
};

$('song').onchange = async (e) => {
  const f = e.target.files[0];
  e.target.value = '';
  if (!f || !locked) return;
  $('song-text').textContent = 'Adding your locked key to the end of the song…';
  try {
    const bytes = new Uint8Array(await f.arrayBuffer());
    const off = new OfflineAudioContext(2, 1, S.RATE);
    const buf = await off.decodeAudioData(bytes.buffer);
    const chans = [buf.getChannelData(0), buf.numberOfChannels > 1 ? buf.getChannelData(1) : buf.getChannelData(0)];
    const song = S.songWithKey(chans, locked, buf.sampleRate);
    // check the backup before offering it
    S.decode('key', song[0], buf.sampleRate);
    const a = $('dl-song');
    a.href = URL.createObjectURL(new Blob([S.toWav(song, buf.sampleRate)], { type: 'audio/wav' }));
    a.download = f.name.replace(/\.[^.]+$/, '') + ' (mQoin backup).wav';
    a.hidden = false;
    $('song-text').textContent = 'Your song backup is ready. Its last 4 seconds are your locked key. Post it if you like; it is useless without your 25 words.';
  } catch (err) {
    $('song-text').textContent = 'That song could not be read: ' + err.message;
  }
};

function playSound(kind, body, level) {
  audio();
  const [L, R] = S.render(kind, body, ctx.sampleRate);
  const buf = ctx.createBuffer(2, L.length, ctx.sampleRate);
  buf.copyToChannel(L, 0); buf.copyToChannel(R, 1);
  const src = ctx.createBufferSource(), gain = ctx.createGain();
  gain.gain.value = level;
  src.buffer = buf;
  src.connect(gain).connect(ctx.destination);
  src.start();
}
$('play-addr').onclick = () => playSound('address', addressBody(), 0.3);
let forgetArmed = false;
$('forget').onclick = () => {
  if (locked && !forgetArmed) {
    forgetArmed = true;
    $('forget').textContent = 'Press again to forget';
    say('If you have not saved your key sound or a song backup, and written down your 25 words, this wallet and its coins are gone for good.');
    return;
  }
  forgetArmed = false;
  $('forget').textContent = 'Forget on this device';
  locked = null;
  secret = null;
  if (V.record()?.address === state.address) V.forget();
  say('');
  setAddress(null);
};
window.addEventListener('beforeunload', (e) => { if (draft) { e.preventDefault(); e.returnValue = ''; } });

// ---------- kept on this device (passkey) ----------
$('device-save').onclick = async () => {
  if (!secret) return;
  $('device-save').disabled = true;
  say('Follow your phone\'s prompt to save a passkey for FrostHum…');
  try {
    await V.save(secret);
    say('Your wallet is kept on this device. Next time, unlock it with your fingerprint, face or screen lock.');
    showWallet();
  } catch (e) {
    say(e.name === 'NotAllowedError' ? 'The passkey prompt was closed. Nothing was saved.' : e.message);
  } finally {
    $('device-save').disabled = false;
  }
};
async function openDevice() {
  say('Unlocking with this device…');
  try {
    const b = await V.open();
    const seed = await S.unlockSeed(b.locked, b.phrase);
    const { address } = S.walletFromSeed(seed);
    seed.fill(0);
    if (address !== b.address) throw new Error('the wallet kept here does not match its own address');
    locked = b.locked;
    secret = { phrase: b.phrase, locked: b.locked, address };
    say('Unlocked.');
    setAddress(address, b.locked[0]);
  } catch (e) {
    say(e.name === 'NotAllowedError' ? 'The unlock prompt was closed.' : e.message);
  }
}
$('device-open').onclick = openDevice;
$('device-open2').onclick = openDevice;

// ---------- Google Drive backup ----------
for (const el of document.querySelectorAll('[data-drive]')) el.hidden = !D.available();
$('drive-save').onclick = async () => {
  if (!secret) return say('Open your wallet with your 25 words first.');
  const pw = $('drive-pw').value;
  if (pw !== $('drive-pw2').value) return say('The two passwords are not the same.');
  const problem = D.passwordProblem(pw);
  if (problem) return say(problem);
  $('drive-save').disabled = true;
  say('Sealing your backup and saving it to Google Drive…');
  try {
    await D.save(secret, pw);
    $('drive-pw').value = $('drive-pw2').value = '';
    say('Saved to your Google Drive and checked. Remember the backup password: it is not stored anywhere.');
  } catch (e) {
    say(e.message);
  } finally {
    $('drive-save').disabled = false;
  }
};
$('drive-restore').onclick = async () => {
  $('drive-restore').disabled = true;
  say('Opening your Google Drive backup…');
  try {
    const b = await D.restore($('drive-restore-pw').value);
    const seed = await S.unlockSeed(b.locked, b.phrase);
    const { address } = S.walletFromSeed(seed);
    seed.fill(0);
    if (address !== b.address) throw new Error('the Drive backup does not match its own address');
    locked = b.locked;
    secret = { phrase: b.phrase, locked: b.locked, address };
    $('drive-restore-pw').value = '';
    say('Restored from Google Drive.');
    setAddress(address, b.locked[0]);
  } catch (e) {
    say(e.message);
  } finally {
    $('drive-restore').disabled = false;
  }
};

// ---------- FrostWeaver miner (real rounds only) ----------
const weave = new M.Weave($('weave'));
let weaveSound = null, rewardVoice = null, lastBlock = null;
async function pollMiner() {
  let m;
  try { m = await api('/api/miner'); } catch {
    $('mine-status').textContent = 'Mining needs the mQoin server with a FrostQore node.';
    return;
  }
  const r = M.progress(m), plan = M.planFor(m);
  weave.set(r, plan);
  if (ctx && weaveSound) weaveSound.set(r, plan?.body.carrier);
  $('mine').disabled = !m.available || m.running || !state.address;
  if (!m.available) $('mine-status').textContent = 'Mining is off on this server. It needs a node and MQOIN_MINER=1.';
  else if (!state.address) $('mine-status').textContent = 'Make or open a wallet to mine to it.';
  else if (m.error) $('mine-status').textContent = `The round stopped: ${m.error}`;
  else if (m.block?.hash) {
    $('mine-status').textContent = `Block ${m.block.height} accepted. Reward ${m.block.payout || ''} FQN. Its sound is playing.`;
    if (lastBlock !== m.block.hash && ctx) {
      lastBlock = m.block.hash;
      weaveSound?.stop();
      rewardVoice = rewardVoice || new T.BlockVoice(ctx, master);
      rewardVoice.play(T.plan({ height: m.block.height, hash: m.block.hash }), 0, 0.5);
    }
  } else if (m.running) {
    $('mine-status').textContent = m.part === 'A'
      ? `Part A: writing the wave, ${m.sec} of 150 s`
      : `Part B: RandomX search, ${m.sec} of 150 s${m.solved ? ', solution found, finishing the round' : ''}`;
  } else $('mine-status').textContent = 'Ready. A round takes 5 minutes.';
}
$('mine').onclick = async () => {
  audio();
  weaveSound = weaveSound || new M.WeaveSound(ctx, master);
  rewardVoice?.stop();
  try { await api('/api/miner/start', { address: state.address }); } catch (e) { $('mine-status').textContent = e.message; }
  pollMiner();
};
setInterval(pollMiner, 3000);
pollMiner();

if ('serviceWorker' in navigator) navigator.serviceWorker.register('sw.js').catch(() => {});
showWallet();
loadBlocks();
