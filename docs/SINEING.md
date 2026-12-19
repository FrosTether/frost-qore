# SINEing — send Qoins by sound

Status: design spec, not built. Owner: Jacob T. Frost. Branch: `docs/sineing`.

SINEing is an opt-in feature of the Qoin.me wallet. It moves an already
signed FrostQoin payment from one phone to another as audio, so a transfer
can be handed over with no internet on either side. It is a feature inside
Qoin.me, not a separate app and not the main way the wallet works.

The name is the point: the payment is **signed**, then sent as a **sine**.

## What SINEing is and isn't

- It carries a **signed payment** (`Payment::bytes()`, 5375 bytes with an
  anchor). Nothing else goes over audio.
- It never carries a private key, seed, backup, password or `.qme` file.
  Anyone in the room can record the sound, so only data that will be public
  on the chain anyway is allowed.
- It does not settle anything. The network decides when the payment is
  mined. SINEing only moves the signed bytes.
- It does not replace normal send. It's a button next to it.

## User flow

Sender

1. Opens Send, enters recipient lock or `.qoin.me` name and amount.
2. Taps **SINE it** instead of Send. Qoin.me signs the payment as usual.
3. The phone plays the SINE. The screen shows progress and a short check code
   (the first 6 hex characters of the payment id) so both people can compare.

Receiver

1. Opens Receive and taps **Listen**. Only now does Android ask for the
   microphone, and only while this screen is open.
2. The phone decodes the frame, checks the signature and that the recipient
   is this wallet, and shows the amount and check code.
3. The payment is shown as **SINEd · waiting**. It turns into
   **SINEd · confirmed** once a node has mined it.
4. Whichever phone reaches a node first relays the payment. Both may relay;
   the network accepts it once.

## Frame format (v1)

| Field | Bytes | Notes |
|---|---|---|
| Magic | 4 | `SINE` |
| Version | 1 | `0x01` |
| Network id | 32 | Receiver refuses frames for another network |
| Length | 2 | Payment length, big endian |
| Payment | 5375 | Exactly `Payment::bytes()` |
| SHA3-256 of all above | 32 | Integrity check before parsing |

The frame is split into numbered blocks with forward error correction
(Reed–Solomon or similar), so a cough or a clatter doesn't ruin the whole
transfer and missing blocks can be replayed on their own.

## Audio

- Multi-tone FSK in the audible band, carried on clean sines so it sounds
  like FrostQoin rather than a fax machine.
- A short sync tone at the start; the 40 Hz FrostSync is too low for phone
  speakers and mics and is not used here.
- Expected time is the honest catch: about 54 kbit after error correction.
  At 1 kbit/s that's close to a minute; at 4 kbit/s about 14 seconds. Phase 1
  measures real phones before any rate is promised.
- Fallback: if audio fails, show the same frame as a sequence of QR codes.

## Security rules

1. **Signed payments only.** The encoder refuses any input that isn't a
   parseable `Payment`.
2. **Verify before showing.** The receiver checks the frame hash, the network
   id, the ML-DSA-65 signature and that the recipient lock is its own before
   it shows an amount.
3. **Forgeries are harmless.** A fake SINE fails the signature check.
4. **Replays are harmless.** A recorded SINE replays the same payment id,
   which the network accepts once. The wallet ignores ids it already has.
5. **Pending is not paid.** Until a node has mined it, a SINE can be a
   double-spend. The UI must never show pending SINEs as spendable balance.
6. **Offline cap.** A wallet will not SINE more than a set amount (owner
   picks) until it has synced again.
7. **Mic only on Listen.** `RECORD_AUDIO` is requested at runtime on the
   Listen screen and released when it closes. No background listening.

## The anchor window — blocker for long offline use

Every spend carries a recent block anchor, and consensus only accepts anchors
in the last 3 block hashes (`recent: [Hash; 3]` in
`crates/qoin-consensus/src/lib.rs`, `window_ok`). Wallets sign with
`recent[1]`. With 300-second blocks, a signed payment expires about 10–15
minutes after the sender last synced.

So with today's rules, SINEing works for **short offline gaps**: the sender
synced recently and the receiver (or sender) reaches a node within minutes.
It does not work for a phone that has been offline for hours.

Options, owner's call:

- **A. Keep the rule.** SINEing is "offline for minutes". Simple, no
  consensus change. The UI shows how long the SINE stays valid.
- **B. Longer window for SINE payments.** A separate payment kind with, for
  example, a 288-block (24-hour) anchor window. Needs a consensus change and
  a new network id, and makes double-spend races last longer.
- **C. Hardware-enforced wallets.** Not possible on stock Android without
  secure-element work; out of scope for v1.

**Owner's pick (Dec 19, 2026): A, with confirmation held until later.**
The 3-block rule stays. A received SINE is never confirmed on the spot:

1. Receiver shows **SINEd · waiting**. It is not counted as balance.
2. If either phone reaches a node before the anchor expires, the payment is
   mined and the SINE becomes **SINEd · confirmed**.
3. If the anchor expires first, the payment as sent is dead. The sender's
   wallet keeps a local promise record and locks that coin so it can't be
   spent elsewhere from this wallet. On its next sync it re-signs the same
   input, recipient and amount with a fresh anchor and relays it.
4. The receiver's wallet matches the new payment to the SINE by input,
   recipient and amount (the payment id changes with the anchor) and marks
   it confirmed.
5. If the coin is spent some other way first, the receiver shows
   **SINE failed**.

The receiver's only protection between SINE and confirmation is the offline
cap: a waiting SINE is a promise from the sender, not money yet. Only the
sender can re-sign, so a sender who never comes back online means the SINE
never confirms.

Also note: each block has a single payment slot, so many SINEs arriving at
once queue behind each other.

## Rollout

| Phase | What | Gate to move on |
|---|---|---|
| 0 | This spec; anchor option A with held confirmation (picked); owner still picks the offline cap | Cap written here |
| 1 | Audio modem test page: two phones swap a dummy 5375-byte frame; measure speed and error rate in a quiet room, a kitchen and outdoors | Reliable under 60 s in a normal room |
| 2 | Send on Android (Qoin.me has no send yet) on the zero-value test chain at test.finux.tech | A normal spend mined from a phone |
| 3 | SINEing in Qoin.me behind a settings switch, off by default, test chain only | Two phones, airplane mode, SINE mined after reconnect; replay and forgery tests pass |
| 4 | SINEing on by default on the test chain; tagline: "SINEing: send Qoins with sound. No signal needed." | No open security issues from phase 3 |
| 5 | Mainnet, only after mainnet launch and an outside review | Owner sign-off |

## Words in the app

- Button: **SINE it**
- Receiver: **Listening…**
- States: **SINEd · waiting**, **SINEd · confirmed**, **SINE failed**
