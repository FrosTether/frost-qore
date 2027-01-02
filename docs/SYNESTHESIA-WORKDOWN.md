# Workdown: synesthesia validator and Qoin.me mobile

Status: plan only. Nothing here is built. Written from a read of branch `claude/durable-node-remote-peers`; nothing was compiled or run. Lines marked **Assumption** were not confirmed in code.

## Summary

Two deliverables:

1. **Synesthesia validator.** Given a block, say which of the nine solfeggio tones (174, 285, 396, 417, 528, 639, 741, 852, 963 Hz) it carries, show that as a colour, note an optional bio tone, and label a block with none of the nine a **quaron** block, which is discarded.
2. **Qoin.me mobile** (also called My.Qoin) showing that result, and requiring "a bioscan or a picked solfeggio" when a wallet is made.

Most of the deciding logic already exists. The new work is a small shared library, a colour table, a display-only listener, a bio commitment made on the phone, and app screens. The accept/discard decision stays integer-only and comes from the block, never from a microphone. Mainnet stays gated; wallet keys and the Android signing key are untouched.

## What exists today (reuse, do not rebuild)

| Need | Already there |
| --- | --- |
| The nine tones | `SOLFEGGIO_HZ` in `crates/qoin-primitives/src/tape_b.rs`; `SOLFEGGIO`, `NO_TONE` in `crates/qoin-consensus/src/shared.rs` |
| Which carrier a block's audio plays | `tape_b::carrier_hz(seed)` (wave seed mod 9), `genesis::carrier(seed)`, `TrackWave::frequencies(second)` |
| The exact waveform, integer-only | `TrackWave::frame`, `write_pcm`, `write_wav`, `WaveHalf`, `pcm_digest` (tape_b.rs); `sine_digest` (shared.rs) |
| Refusing a block outside the nine | `check_tone` (shared.rs), called in `State::verify` and `Share::draw_on`; tone is committed under `QOIN/TONE/1` and `QOIN/SHARE/2` (`crates/qoin-consensus/src/lib.rs`). Tests at shared.rs lines 488-521 |
| Proof that a node rebuilt the sine | `Verify`, `verify-job` / `verify` in `crates/qoin-node/src/main.rs`; `frostweaver --verify` / `--icelink` (docs/VERIFIERS.md) |
| Putting any 32-byte hash on chain with no rule change | `frostweaver PORT HASH --icelink` ("Notarizing something else", docs/VERIFIERS.md) |
| Showing a block's tone | `apps/icelynx/src/main.rs` `tone()` prints `tone=528Hz`; `web.rs` serves `/api/chain`; `icelynx.html` |
| Phone: pick a tone, play the block, draw it | `android/weaver/.../MainActivity.java`: `TONES` spinner, `AudioTrack` playback, `Scope` view of the real samples |
| Phone: wallet, fingerprint/face unlock, node queries | `android/src/dev/finux/qoin/` (`PhoneKey`, `Vault`, `KeyFile`, `Node`), `android/bridge.c`, `crates/qoin-wallet/src/mobile.rs` |
| Phone tests | `android/tests/` (`Flow.java`, `Smoke.java`, `WeaverSmoke.java`, `host.sh`, `emulator.sh`, `weaver.sh`) |
| Independent audio check | `scripts/check-wave.py`, `scripts/genesis-wav.py` |

What does not exist anywhere in the repo: the words quaron, bioscan or synesthesia; any colour mapping; any bio field or commitment; any microphone use (neither manifest asks for `RECORD_AUDIO`).

## Where the code differs from the rule as stated

Read these before the work packages; they drive decisions D1 to D3.

1. **A block has two tones, and they are unrelated.** The committed tone byte is the one the winner's wallet was made under, named by the miner. The tone the audio actually plays is `wave seed mod 9`. A block committed as 528 usually sounds like something else. "Which of the nine is playing" and "the committed tone index" are different answers.
2. **The audible carrier can never be outside the nine** on an ordinary block, because of the mod 9. Only the committed byte can be invalid, and `check_tone` already refuses that block. So "quaron" is today's refused block, given a name.
3. **432 Hz is refused.** A charter chain can no longer choose it: block 0 must play one of the nine, like every other block. `resonance::TUNERS_HZ` in consensus lib.rs still lists 432, 777 and 888 for the optional device witness, which decides nothing about a block.
4. **Most networks carry no tone.** `check_tone` requires a tone only on OM-REHEARSAL and charter test chains. QTST, the OM anchor and the mainnet candidate must carry `NO_TONE`, and a tone there is refused. "No tone means discarded" applied everywhere would discard every block on those networks.
5. **The chain cannot check a tone against a wallet** (docs/SOLFEGGIO.md says so), and a bio commitment and a tone commitment are both just 32 bytes. "One or the other" cannot be a chain rule.
6. **Not every second of a valid tape is one of the nine.** The first and last 4 seconds are 40 Hz sync, and the right ear is offset by 4 to 11.11 Hz. Right ear of a 396 Hz block reaches 407.11 Hz, which is nearer 417 than 396. A naive listener would mislabel valid blocks.
7. Smaller: `android/README.md` says Qoin.me asks for no network permission, but `android/AndroidManifest.xml` asks for `INTERNET`. The same README says "My.Qoin is the desktop wallet"; this plan treats My.Qoin and Qoin.me as the mobile app, per Jacob. The Qoin.me app plays a fixed 741 Hz test tone, not block audio.

## Work packages

**WP1. Written spec.** Goal: one page fixing the words: committed tone, carrier, quaron, bio tone, colour, and which of them are consensus (only the committed tone byte and the waveform). Files: new `docs/SYNESTHESIA.md`; one-line pointers in `docs/SOLFEGGIO.md`. Depends on: D1, D2, D3. Accept: every term is defined once; the doc states that colour, bio tone and microphone never affect acceptance; 432 Hz is listed as not one of the nine.

**WP2. Verdict library.** Goal: one pure, integer-only function that takes a block and network and returns: committed tone (or none), carrier Hz, `quaron` yes/no, colour index. It calls `check_tone` and `carrier_hz`; it adds no rule. Files: new module `crates/qoin-consensus/src/synesthesia.rs` (**Assumption:** a module is lighter than a new crate on this laptop), exported from `lib.rs`. Depends on: WP1. Accept: for all nine indices the verdict matches `SOLFEGGIO`; tone 9 and `NO_TONE` on a fair network give quaron and `State::verify` refuses the same block; a `NO_TONE` block on a network with no tone rule gives "no tone rule here", not quaron (per D2); `TONE0432` genesis gives the verdict chosen in D1; no floating point in the module (grep for `f32`/`f64` in the test script).

**WP3. Colour table.** Goal: nine fixed colours, one per tone, plus one "quaron" colour and one "bio" accent, as integer RGB constants with a text label each so colour is never the only signal. Files: `synesthesia.rs`; the same table copied into `apps/icelynx/src/icelynx.html` and the Android apps, with a test that the copies match. Depends on: D4, WP2. Accept: nine distinct colours; each pair passes a stated minimum contrast against the dark background; table equality test passes in Rust, HTML and Java.

**WP4. Tape reader (file check).** Goal: given a WAV or PCM file and a wave seed, say whether it is that block's canonical tape, by exact sample comparison against `TrackWave`, and report the carrier from the seed. No frequency analysis. Files: `synesthesia.rs`; a subcommand in `crates/qoin-tape-b/src/main.rs` (**Assumption:** that binary is the right home; not read). Depends on: WP2. Accept: a tape from `write_wav` passes for its seed and fails for any other seed; one flipped sample fails; result agrees with `scripts/check-wave.py` on the same file.

**WP5. Listener (display only).** Goal: estimate which of the nine is sounding from live samples, for the screen only. Uses the left channel or a mono mix, ignores the 40 Hz sync seconds, needs a clear margin before naming a tone, otherwise shows "unsure". Floating point is allowed here because nothing downstream trusts it. Files: new `android/src/dev/finux/qoin/Listen.java` (shared by both apps, as `Node.java` already is). Depends on: WP3. Accept: fed the canonical tape of each of the nine, names the right tone in all three stages; a 396 Hz tape is never shown as 417; 432 Hz and silence give "unsure"; the 40 Hz sync gives "sync", not quaron; a code-level test proves no listener result reaches any code that builds a share, proof or transaction.

**WP6. Bio commitment, on the phone only.** Goal: turn a bioscan into one blinded 32-byte value: `SHA3-256(domain ‖ random 32-byte salt ‖ local template digest)`. The salt and template stay in the encrypted wallet file. Nothing raw is stored in the clear, logged, backed up unencrypted or sent. Files: `crates/qoin-wallet/src/mobile.rs` (new record inside the existing encrypted body, new format tag; old files still open), `android/bridge.c`, `Vault.java`. Depends on: D3, D5. Accept: two scans of the same person with different salts give unrelated commitments; the commitment cannot be recomputed without the salt; existing QMEGEN01 and QMEQNA03 backups restore unchanged with the same addresses (`android/tests/Flow.java` extended); a packet capture during a scan shows no traffic; wallet keys are byte-identical before and after.

**WP7. "One or the other" at creation.** Goal: Qoin.me will not finish creating a wallet until the owner has either picked one of the nine or completed a bioscan. No silent default (FrostWeaver currently pre-selects 528). This is the only place the rule can be enforced; the chain sees 32 bytes or a tone byte and cannot tell which path was taken, and a modified app can skip it. Files: `android/src/dev/finux/qoin/MainActivity.java`, `android/weaver/.../MainActivity.java`. Depends on: WP3, WP6. Accept: Create is disabled until one choice is made; choosing both is handled as D3 says; the docs state plainly that this is an app rule, in the same words `docs/FAIR-LAUNCH.md` uses for listening.

**WP8. Bio tone playback.** Goal: an optional extra tone the app plays over the block audio. It is an overlay: the canonical tape is hashed by consensus and must not change by one sample. Files: both Android `MainActivity.java`. Depends on: D5, WP5. Accept: `pcm_digest` of what consensus checks is unchanged with the bio tone on; the bio tone's frequency is at least the D5 guard distance from all nine tones, their right-ear offsets, 40 Hz and 432 Hz; WP5 never names it as one of the nine.

**WP9. Validator in IceLynx.** Goal: show verdict, colour and label per block on desktop. Files: `apps/icelynx/src/main.rs`, `web.rs`, `icelynx.html`. Depends on: WP2, WP3. Accept: `/api/chain` carries tone, carrier and quaron fields; the CLI still prints `tone=528Hz` unchanged; the page shows a text label beside every colour; the existing routes stay read-only.

**WP10. Validator screen in Qoin.me.** Goal: the phone shows the current block's committed tone, carrier, colour, listener estimate and any bio accent, using `Node.java` for read-only queries. Files: `android/src/dev/finux/qoin/MainActivity.java`, `android/AndroidManifest.xml` (microphone permission only if D6 says yes), `android/README.md` (fix item 7), `docs/QOIN-ME.md`. Depends on: WP5, WP7, WP9. Accept: new cases in `android/tests/Smoke.java` and `emulator.sh`; the app works with the microphone refused; same signing certificate as the current release, so it installs as an update; no mainnet endpoint, no funds support.

**WP11. Gate check.** Goal: confirm nothing above weakened the mainnet gate. Files: none new; run `scripts/mainnet-preflight.py`, `scripts/release-gate.sh`, and the CI in `.github/workflows/qoin-ci.yml`. Depends on: all. Accept: preflight result unchanged from before WP1; `RULES` in `genesis.rs` and every network id unchanged unless D1 or D3 chose a rule change, in which case the label and id change together and test chains restart with fresh data.

## What can run in parallel

- After WP1: WP2, then WP3 and WP4 side by side.
- WP5, WP6 and WP9 are independent of each other once WP3 is done.
- WP7 and WP8 follow WP6; WP10 comes last; WP11 closes.
- Builds should run in CI, not on the 3.3 GB laptop. Only one agent should edit each Android `MainActivity.java` at a time, and this worktree already has uncommitted node changes from other work.

## Decisions only Jacob can make

- **D1. Is a 432 Hz genesis a quaron block?** Decided: yes. `CHARTER_HZ` now holds only the nine.
- **D2. Which tone does "playing" mean, and where does quaron apply?** Committed tone, audible carrier, or both shown side by side (recommended: show both, discard on the committed byte only, which is what the code does). And confirm quaron applies only on networks that have a tone rule, leaving the mainnet candidate as it is until its own review.
- **D3. Does the bio commitment go on chain at all?** Options: stay on the phone; notarize it through the existing `--icelink` path (no rule change, but it is public and permanent); or add a block field (rule change, new network id). Also: if someone has both a bioscan and a tone, which one counts.
- **D4. The nine colours.** Pick them, or approve a proposed table.
- **D5. How the bio tone's frequency is chosen.** It must sit outside a guard band around every one of the nine, and must not identify anyone. A frequency computed from the face or voice leaks the person to anyone in earshot. Safer: one fixed public frequency for everyone, or one drawn from the random salt.
- **D6. Microphone.** Whether Qoin.me asks for it at all. Without it the app can still analyse the samples it is playing itself.
- **D7. What "bioscan" means in practice.** Android's fingerprint/face unlock gives the app a yes/no, never a template. A commitment to a real biometric needs the app's own camera or voice capture, which is the part with privacy and legal weight.

## Risks

- **Biometrics are permanent.** A leaked salt plus a guessable template could link a person to a commitment forever. Keeping it off chain (D3) is the only full protection. Biometric data is regulated in many places; get advice before shipping WP6.
- **Calling an app rule a chain rule.** Listening, "one or the other" and the bio tone are all things a modified app can skip. Say so wherever they are described.
- **A tone is not identity or entry.** All nine are public; docs/GENESIS.md already says a tone cannot be the invitation.
- **Listener errors.** Phone speakers, room noise and the binaural offsets make live detection unreliable. It must never gate anything.
- **Rule drift.** Any change to `check_tone`, `CHARTER_HZ` or the block format is a fork of the test chains and touches mainnet acceptance.
- **Two copies of the tone list and colours** (Rust, Java, HTML) can drift; WP3's equality test is the guard.
- **Unverified here:** nothing in this plan was compiled or tested, and `Smoke.java`, `crates/qoin-tape-b/src/main.rs` and the CI workflow were not read in full.
