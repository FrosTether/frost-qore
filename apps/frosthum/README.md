# FrostHum (mQoin): listen to the chain, get paid in sound money

FrostHum lives in FrostQore at `apps/frosthum`. It moved here from the frost-wownero branch `mqoin/listener-app`.

FrostHum is the SoundCloud-style listener app for mQoin, paid in FrostQoin (FQN). It is a Wownero-like coin built on Jacob T. Frost's own quantum-safe FrostQore work, not a Wownero fork: RandomX proof of work, like Wownero and Monero, with ML-DSA keys (NIST FIPS 204) in place of the elliptic-curve keys a quantum computer could break. Wallets use ML-DSA-87, the highest NIST level.

Everything here runs on the zero-value FrostQore test chain. Test coins have no value.

| Part | What it does | Where |
| --- | --- | --- |
| Listener app | Plays every block as a 5-minute stereo track. The block hash picks a solfeggio tone and a binaural beat; the screen shows the left ear, the right ear and the difference between them. A block's last 4 seconds are the next block's first 4 (the tangle, 40 Hz beat). | `web/` |
| 4-second wallet | You pick the solfeggio your wallet is made under; it opens the wallet's sounds. Your wallet is a 4-second sine that holds a 256-bit random ML-DSA-87 seed, locked with a 25-word phrase the app makes (like Monero's 25 words). A second, shareable 4-second sound carries only your address. | `web/sine4.js`, `tools/sinewallet` |
| Song backup | Adds the locked key sound to the end of any song. Post it anywhere; restore from a download of it plus the 25 words. Survives MP3, AAC and Opus. | `web/app.js`, `sinewallet song` |
| Keep on this phone | Locks the wallet behind the fingerprint, face or screen lock with a passkey (WebAuthn PRF). No password; the 25 words are the way back on a new device. | `web/device.js` |
| Google Drive backup | Optional. Saves the 25 words and locked key to the user's own hidden Drive app folder, sealed with a backup password. Needs an OAuth client ID in `web/config.js`. | `web/drive.js` |
| Listen to mine | A gateway in front of the FrostQore node passes a phone's RandomX shares only while that address is playing music in FrostHum. Each 5-minute block pays 80% across the listeners' shares of the last 12 blocks and 20% to the verifier nodes that rebuilt the previous block's sine in FrostQore's consensus. There is no fixed payout and no owner cut: running the node earns nothing, and with no one listening no block is sealed. | `server/listen_server.py`, `deploy/first-listen-node.sh` |
| Trip mode and sigils | A full-screen kaleidoscope drawn from the two ears of the playing block, turning at the binaural beat, and a rosette sigil for every block and wallet. qoin.me names show beside addresses that registered one. | `web/trip.js` |
| FrostWeaver miner view | Shows a real FrostWeaver round as it runs: noise while Part A writes the wave, resolving while Part B searches with RandomX. The accepted block's own sound plays as your reward. Nothing is shown without a real round. | `web/miner.js`, `/api/miner` |
| Irrational emission | Proposed block reward: 31.337 FQN at block 0, then 31.337 × e^(−n/859,973), halving every 5 years 8 months, with a tail of 1/φ = 0.61803398 FQN. | `docs/EMISSION.md`, `tools/emission.py` |

## Why the sine stores a locked key instead of being the key

A sound made from a few chosen frequencies is guessable: there are only so many tones and orders, and anyone could try them all. So the wallet starts from 256 random bits from the operating system, and the 4-second sound records those bits exactly.

The sound never holds the key in the clear. It holds the key locked with 25 random words, stretched with Argon2id. Someone who copies or overhears the sound, or downloads your song backup, still cannot spend without the words. The words carry 264 random bits, so guessing them is as hopeless as guessing the key. Keep the words on paper and never post them.

## ML-DSA-87 on the chain

FrostQore uses ML-DSA-87 (suite 0x0104) for spending and for qoin.me names, so FrostHum wallets can receive, spend and own a name. ML-DSA-65 is only read when importing old keys. A "Register name" button in the app is still to do.

## Solfeggio on every mint

Each wallet is made under a solfeggio its owner picks. On the test chain every share and every block winner records that tone, fixed by the mining work, and the gateway passes a share only when its tone matches the one the app reported. QoinWeaver asks for the tone, and `frostweaver SERVER:47110 YOUR_ADDRESS --share 852` names it.

## Private links (fOTR v2)

The first listen node also opens `fotr://SERVER:47120#FINGERPRINT`, a post-quantum (ML-KEM-1024 + X25519), forward-secret, deniable channel. frostweaver, icelynx and verifiers take that address anywhere they take HOST:PORT. See FrostQore's docs/FOTR.md.

## The first listen node

On a fresh Ubuntu server, one command builds FrostQore and starts the node, the app, the gateway and the block sealer:

```sh
git clone -b frosthum/app https://github.com/FrosTether/frost-qore && sudo bash frost-qore/apps/frosthum/deploy/first-listen-node.sh
```

It prints the app address and the miner address for QoinWeaver.

A verifier node earns from each block's 20% by rebuilding the previous block's sine and proving it with RandomX work, from any machine with FrostQore built:

```sh
while true; do frostweaver fotr://SERVER:47120#FINGERPRINT YOUR_ADDRESS --verify; sleep 20; done
```

## Putting it up

From this folder, one command puts the app at hum.finux.tech on Cloudflare (it asks you to sign in to Cloudflare the first time):

```sh
npx wrangler@4 deploy
```

The live page runs on demo blocks with listening rewards off until the listen server runs on a machine with a FrostQore node.

## Try it on your computer

```sh
python3 apps/frosthum/server/listen_server.py
```

Then open http://127.0.0.1:8314. Without a node it plays demo blocks and keeps rewards in a test ledger (`mqoin-data/rewards.jsonl`). See `docs/SETUP.md` to connect a FrostQore test node, the payer wallet and the miner.

## Tests

```sh
node --test apps/frosthum/tests/*.test.mjs
node apps/frosthum/tests/lossy-song.mjs          # needs ffmpeg
python3 apps/frosthum/tests/test_server.py
python3 apps/frosthum/tools/emission.py --check
cargo test --release --manifest-path apps/frosthum/tools/sinewallet/Cargo.toml
```

The browser (noble post-quantum) and Rust (fips204) code give the same address for the same seed, and each reads the other's wallet sounds.
