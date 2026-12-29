# SINEing — send Qoins by sound

Status: consensus rules built on the test chains; audio and app not built yet. Owner: Jacob T. Frost. Branch: `docs/sineing`.

SINEing is an opt-in feature of the Qoin.me wallet. It moves an already
signed FrostQoin payment from one phone to another as audio, so a transfer
can be handed over with no internet on either side. It is a feature inside
Qoin.me, not a separate app and not the main way the wallet works.

The name is the point: the payment is **signed**, then sent as a **sine**.

## What SINEing is and isn't

- It carries a **signed payment** (`Payment::bytes()`, 7333 bytes with an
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
| Payment | 7333 | Exactly `Payment::bytes()` |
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
   id, the ML-DSA-87 signature and that the recipient lock is its own before
   it shows an amount.
3. **Forgeries are harmless.** A fake SINE fails the signature check.
4. **Replays are harmless.** A recorded SINE replays the same payment id,
   which the network accepts once. The wallet ignores ids it already has.
5. **Pending is not paid.** Until a node has mined it, a SINE can be a
   double-spend. The UI must never show waiting SINEs as spendable balance.
6. **Offline cap.** A wallet will not SINE more than a set amount (owner
   picks) until it has synced again.
7. **Mic only on Listen.** `RECORD_AUDIO` is requested at runtime on the
   Listen screen and released when it closes. No background listening.

## The anchor window

Every spend carries a recent block anchor. Normal payments must still use one
of the last 3 block hashes (`SPEND_WINDOW`), so they expire about 10–15
minutes after the sender last synced.

**Built (Dec 19, 2026, owner's call): SINEd payments get a 288-block window
(`SINE_WINDOW`, about 24 hours at 300 s).** Consensus changes in
`crates/qoin-consensus/src/lib.rs`:

- `Payment` has a `sine` flag. On the wire a SINEd payment is 7334 bytes:
  the suite id, then the mark `S`, then the normal anchored layout.
- It is signed under its own tag, `QOIN_SINE_V1`, so a SINE can't be turned
  into a normal payment or back without breaking the signature.
- `State` keeps the last 288 block hashes. Normal payments are checked
  against the newest 3; SINEd payments against all 288.
- Only the zero-value test chains accept SINEs (`sine_network`: QTST and
  OM-REHEARSAL). The OM anchor and QOIN mainnet refuse to sign or accept
  them until a mainnet decision is made.
- New network ids, because the rules changed: QTST v6
  (`.../spend-window-3/sine-window-288`) and OM-REHEARSAL v3
  (`QOIN/OM-REHEARSAL/v4-split-65-20-10-5/zero-value/sine-window-288`). Old QTST v5 and
  rehearsal v1 data won't load on the new nodes.
- Wallet CLI: `qoinlocker sine PORT WALLET INPUT LOCK ATOMS FEE OUT` asks the
  node for the tip, signs a SINEd payment and writes the 7334-byte file.
- Test: `qtst_tests::sine_window` checks the round trip, kind flipping,
  network refusal, the 3-block normal expiry, the last valid SINE block, the
  first expired one, and that a SINE spends a coin only once.

The tradeoff: a double-spend race can now last up to 24 hours instead of
minutes, which is why confirmation is still held.

**Confirmation is held until later.** A received SINE is never confirmed on
the spot:

1. Receiver shows **SINEd · waiting**. It is not counted as balance.
2. If either phone reaches a node within about 24 hours, the payment is
   mined and the SINE becomes **SINEd · confirmed**.
3. If the 24-hour window passes first, the payment as sent is dead. The sender's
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
| 0 | This spec; 288-block SINE window built with held confirmation; owner still picks the offline cap | Cap written here |
| 1 | Audio modem test page: two phones swap a dummy 7333-byte frame; measure speed and error rate in a quiet room, a kitchen and outdoors | Reliable under 60 s in a normal room |
| 2 | Send on Android (Qoin.me has no send yet) on the zero-value test chain at test.finux.tech | A normal spend mined from a phone |
| 3 | SINEing in Qoin.me behind a settings switch, off by default, test chain only | Two phones, airplane mode, SINE mined after reconnect; replay and forgery tests pass |
| 4 | SINEing on by default on the test chain; tagline: "SINEing: send Qoins with sound. No signal needed." | No open security issues from phase 3 |
| 5 | Mainnet, only after mainnet launch and an outside review | Owner sign-off |

## Words in the app

- Button: **SINE it**
- Receiver: **Listening…**
- States: **SINEd · waiting**, **SINEd · confirmed**, **SINE failed**
