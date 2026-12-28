// Google Drive backup of the wallet, in the user's own hidden app-data folder.
//
// The backup holds the 25 words and the locked key, sealed with AES-256-GCM
// under a key stretched from a password the user picks (Argon2id, the same
// cost as the key sound). Restoring needs the user's Google sign-in and that
// password. Google sees only the sealed file. The app asks for the
// drive.appdata scope alone, so it can't see any other file in their Drive.
//
// Setup: put your OAuth client ID (type "Web application", with this site as
// an authorized JavaScript origin) in config.js as GOOGLE_CLIENT_ID.
import { argon2idAsync } from './vendor/pq.js';
import { ARGON } from './sine4.js';
import { GOOGLE_CLIENT_ID } from './config.js';

const SCOPE = 'https://www.googleapis.com/auth/drive.appdata';
const NAME = 'frosthum-wallet.json';
const FORMAT = 'frosthum-drive-backup-1';
const enc = new TextEncoder(), dec = new TextDecoder();
const b64 = (u8) => btoa(String.fromCharCode(...u8));
const unb64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

export const available = () => !!GOOGLE_CLIENT_ID;

export function passwordProblem(pw) {
  if (pw.length < 12) return 'Use a password of at least 12 characters.';
  if (/^(.)\1+$/.test(pw)) return 'That password is one character repeated.';
  return null;
}

let gis = null;
function loadGis() {
  if (gis) return gis;
  gis = new Promise((ok, fail) => {
    const s = document.createElement('script');
    s.src = 'https://accounts.google.com/gsi/client';
    s.onload = () => ok(window.google.accounts.oauth2);
    s.onerror = () => fail(new Error('Google sign-in could not load'));
    document.head.append(s);
  });
  return gis;
}

// Asks the user to sign in with Google and allow the app-data folder only.
async function token() {
  const oauth = await loadGis();
  return new Promise((ok, fail) => {
    const client = oauth.initTokenClient({
      client_id: GOOGLE_CLIENT_ID,
      scope: SCOPE,
      callback: (r) => (r.error ? fail(new Error('Google sign-in was not finished')) : ok(r.access_token)),
      error_callback: () => fail(new Error('Google sign-in was closed')),
    });
    client.requestAccessToken({ prompt: '' });
  });
}

async function drive(tok, url, opts = {}) {
  const res = await fetch(url, { ...opts, headers: { Authorization: `Bearer ${tok}`, ...(opts.headers || {}) } });
  if (!res.ok) throw new Error(`Google Drive said ${res.status}`);
  return res;
}

async function sealKey(password, salt) {
  const raw = await argon2idAsync(enc.encode(password), salt, { ...ARGON, dkLen: 32 });
  const key = await crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt', 'decrypt']);
  raw.fill(0);
  return key;
}

async function findBackup(tok) {
  const q = new URLSearchParams({ spaces: 'appDataFolder', q: `name = '${NAME}'`, fields: 'files(id,modifiedTime)', orderBy: 'modifiedTime desc' });
  const { files } = await (await drive(tok, `https://www.googleapis.com/drive/v3/files?${q}`)).json();
  return files[0] || null;
}

// Saves (or replaces) the backup. secret = { phrase, locked: Uint8Array(52), address }.
export async function save(secret, password) {
  const problem = passwordProblem(password);
  if (problem) throw new Error(problem);
  const salt = crypto.getRandomValues(new Uint8Array(16)), iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = enc.encode(JSON.stringify({ phrase: secret.phrase, locked: b64(secret.locked) }));
  const key = await sealKey(password, salt);
  const sealed = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: enc.encode(FORMAT + secret.address) }, key, plain));
  plain.fill(0);
  const doc = JSON.stringify({ format: FORMAT, address: secret.address, kdf: { name: 'argon2id', ...ARGON, dkLen: 32 },
    salt: b64(salt), iv: b64(iv), sealed: b64(sealed), saved: new Date().toISOString() });
  const tok = await token();
  const old = await findBackup(tok);
  const meta = old ? {} : { name: NAME, parents: ['appDataFolder'] };
  const body = new FormData();
  body.append('metadata', new Blob([JSON.stringify(meta)], { type: 'application/json' }));
  body.append('file', new Blob([doc], { type: 'application/json' }));
  const url = old
    ? `https://www.googleapis.com/upload/drive/v3/files/${old.id}?uploadType=multipart`
    : 'https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart';
  await drive(tok, url, { method: old ? 'PATCH' : 'POST', body });
  // read it back and open it before saying it is saved
  const back = await restore(password, tok);
  if (back.address !== secret.address) throw new Error('the Drive copy did not read back correctly');
}

// Returns { phrase, locked, address } from the user's Drive.
export async function restore(password, tok) {
  tok = tok || await token();
  const file = await findBackup(tok);
  if (!file) throw new Error('There is no FrostHum backup in this Google account.');
  const doc = await (await drive(tok, `https://www.googleapis.com/drive/v3/files/${file.id}?alt=media`)).json();
  if (doc.format !== FORMAT) throw new Error('That Drive file is not a FrostHum backup.');
  const key = await sealKey(password, unb64(doc.salt));
  let plain;
  try {
    plain = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: unb64(doc.iv), additionalData: enc.encode(FORMAT + doc.address) }, key, unb64(doc.sealed));
  } catch {
    throw new Error('That password does not open the Drive backup.');
  }
  const { phrase, locked } = JSON.parse(dec.decode(plain));
  return { phrase, locked: unb64(locked), address: doc.address };
}
