// Keep the wallet on this device, opened with a fingerprint, face or screen
// lock instead of a password.
//
// The app makes a passkey for this site and asks it for its PRF secret, a
// 32-byte value the phone's secure hardware gives only after the user unlocks
// it. That secret is the AES-256-GCM key for the 25 words and the locked key,
// which are then saved in this browser's storage. Nothing leaves the device.
// The 25 words stay the way back if the device is lost.
// Needs a browser and passkey provider with the WebAuthn PRF extension
// (recent Chrome on Android and desktop, Safari 18 and later).
const KEY = 'frosthum.device';
const enc = new TextEncoder(), dec = new TextDecoder();
const b64 = (u8) => btoa(String.fromCharCode(...new Uint8Array(u8)));
const unb64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
const rand = (n) => crypto.getRandomValues(new Uint8Array(n));

export const supported = () => !!(window.PublicKeyCredential && navigator.credentials && window.isSecureContext);
export function record() {
  try { return JSON.parse(localStorage.getItem(KEY) || 'null'); } catch { return null; }
}

async function prf(credId, salt) {
  const a = await navigator.credentials.get({ publicKey: {
    challenge: rand(32), allowCredentials: [{ type: 'public-key', id: credId }], userVerification: 'required',
    extensions: { prf: { eval: { first: salt } } } } });
  const out = a.getClientExtensionResults().prf?.results?.first;
  if (!out) throw new Error('This device or browser cannot unlock a saved wallet. Use the song or Drive backup instead.');
  return crypto.subtle.importKey('raw', out, 'AES-GCM', false, ['encrypt', 'decrypt']);
}

// secret = { phrase, locked: Uint8Array(52), address }
export async function save(secret) {
  if (!supported()) throw new Error('This browser cannot keep a wallet behind the screen lock.');
  const salt = rand(32);
  const cred = await navigator.credentials.create({ publicKey: {
    rp: { name: 'FrostHum' }, challenge: rand(32),
    user: { id: rand(16), name: 'FrostHum wallet ' + secret.address.slice(0, 8), displayName: 'FrostHum wallet' },
    pubKeyCredParams: [{ type: 'public-key', alg: -7 }, { type: 'public-key', alg: -257 }],
    authenticatorSelection: { residentKey: 'preferred', userVerification: 'required' },
    extensions: { prf: { eval: { first: salt } } } } });
  if (!cred.getClientExtensionResults().prf?.enabled) {
    throw new Error('This device made a passkey but cannot use it to lock a wallet. Use the song or Drive backup instead.');
  }
  const credId = new Uint8Array(cred.rawId);
  const key = await prf(credId, salt);
  const iv = rand(12);
  const plain = enc.encode(JSON.stringify({ phrase: secret.phrase, locked: b64(secret.locked) }));
  const sealed = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: enc.encode(secret.address) }, key, plain);
  plain.fill(0);
  const rec = { format: 'frosthum-device-1', address: secret.address, cred: b64(credId), salt: b64(salt), iv: b64(iv), sealed: b64(sealed) };
  localStorage.setItem(KEY, JSON.stringify(rec));
  const back = await open();
  if (back.address !== secret.address) throw new Error('the device copy did not read back correctly');
}

export async function open() {
  const rec = record();
  if (!rec) throw new Error('No wallet is kept on this device.');
  const key = await prf(unb64(rec.cred), unb64(rec.salt));
  let plain;
  try {
    plain = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: unb64(rec.iv), additionalData: enc.encode(rec.address) }, key, unb64(rec.sealed));
  } catch {
    throw new Error('This passkey does not open the wallet kept here.');
  }
  const { phrase, locked } = JSON.parse(dec.decode(plain));
  return { phrase, locked: unb64(locked), address: rec.address };
}

export function forget() { localStorage.removeItem(KEY); }
