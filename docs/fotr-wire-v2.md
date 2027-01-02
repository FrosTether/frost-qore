# fOTR wire v2 — candidate profile boundary, revision 2

**Status:** Rust and Java now speak the same FOT2 session ([section 4](#4-the-shared-fot2-session)). It is not yet used by any chat screen. The rest is identification and rejection groundwork. Not an authenticated negotiation, new cryptographic protocol, production activation, or post-quantum audit.

This audit identifies the actual code at these source baselines:

- `frost-qore` `75816b35d242b5118b83943df31cd916c282fb31`, `crates/qoin-fotr/src/lib.rs`
- `FrozenOpus` `212a1c0b21187b63231994a20c8c92ea79154d7b` (FroZSine 35), `SignalChannel.java`, `Ice.java`, `SecureChat.java`, `FrostWave.java`, `WaveHandshake.java`, `FrostAudio.java`
- `FrostAIGPT` `5c0fa53b7cfcdb1a7e31b078f47b52b24dd3bafa`, `lib/fotr.ts`

The existing identities, encryption and wire recordings remain unchanged. No signer, package, consensus, production genesis, VPS, or deployment changes.

## 1. Explicit profile selection and candidate recognition

All values below are exact octets. The profile identifier strings are stable labels for diagnostics and explicit codec selection. They are **not authenticated algorithm identifiers**. A prefix can be forged by anyone, including in an invalid ciphertext or a private snapshot.

| Profile candidate | Prefix (hex) | Explicitly selected native consumer | Meaning |
|---|---|---|---|
| `fotr2-session` | `46 4f 54 32` | Rust `qoin_fotr` byte-stream reader | FOT2 frame over TCP/another bounded stream |
| `fotr2-session-768` | `46 4f 54 37` | Rust `qoin_fotr::mlkem768`, Java `Fot2` | The same session with ML-KEM-768 |
| `frozen-lsg1` | `4c 53 47 31` | FroZSine libsignal reader | LSG1 offer/response/message; also used for private session snapshots |
| `frozen-ice1` | `49 43 45 01 01` | FroZSine `Ice.parse` with caller-specified carrier flag | Length-delimited ICE envelope; inner data needs authentication |
| `fotr1-key-container` | `46 4f 54 52 01 01 01` | FrostAIGPT `unlockKey`, after sound-key decode | Passphrase-locked, classical P-256 PKCS#8 key packet |
| `unknown` | all other/truncated prefixes | no default or fallback | Unsupported or not enough bytes |

A prefix match only returns a **candidate**: a recognizable but truncated or otherwise malformed frame may still get a label. Reject it when the selected parser validates lengths, versions, suite, carrier, CRC/tag, cryptographic state and peer identity. The prefix classifier is not a validator and MUST NOT cause automatic dispatch to a second decoder when a selected decoder rejects an input. There is no common wire handshake or upgrade between these candidates.

The three implementations expose the same candidate IDs and compare against the intended profile in their existing native parser. Thus a foreign, unknown or wrong-version input fails closed; existing valid input flows to exactly its original cryptographic implementation.

WAV (`RIFF`), native FLAC (`fLaC`) and Ogg (`OggS`) signatures are not identity or security profiles. A caller must select the corresponding explicit carrier and decode independently. Never infer packet profile from filename, MIME type, a frequency, a checksum, or a short audio sample. Do not transmit, export, or open LSG1 private session snapshots as message data.

## 2. Actual wire and security distinctions

### Rust FOT2

The outer stream frame is `"FOT2" | payload_length:u32 BE | payload[payload_length]`. The length is 1–1,048,576 bytes. The exact-frame vectors below represent one frame only; a streaming reader must allow subsequent frames but not treat additional bytes as part of the first.

The existing handshake is ML-KEM-1024 (`EK=1568`, `CT=1568`) + X25519, long-term **server pin** and optional client identity. The implementation derives state using labelled SHA3-256 `FOTR2/` inputs, custom encrypt-then-MAC with XChaCha20, direction-specific chain keys, ratchet key exchange when speaking after hearing and 256-byte payload buckets. It is not libsignal's wire format, standardized AEAD construction, or an independently audited deniable ratchet. Client identity should only be treated as proven after an authenticated client record has been received, not merely after the initial handshake returns.

Frame hardening in this revision:
- The direct opener and stream reader reject oversized frames; direct header length calculations avoid overflow by subtracting the fixed outer lengths first.
- The frame writer rejects zero-length/oversized payloads before writing any bytes.
- `seal` preflights a conservative maximum plaintext (1,037,052 bytes) before changing ratchet state: worst-case fixed overhead 42 bytes, ratchet header 3,172 bytes, revealed MAC-key fields up to 8,160 bytes, 4-byte plaintext length and 256-byte padding. Existing receiver cap is unchanged. This is a conservative transport-safety bound, not a cipher change.

The current `fotrgate` accepts anonymous connections and forwards decoded commands to the upstream loopback RPC without a separate command allowlist. Do **not** expose it to untrusted peers as-is: a server fingerprint authenticates the server to the client, not every anonymous client's authorization to invoke arbitrary local commands. The public gateway requires an independent ACL/rate-limiting review. A peer that sends many messages without receiving can also grow the pending revealed-MAC queue; no resource-bound or independent cryptographic audit is asserted here.

### Android LSG1 and ICE

LSG1 is `"LSG1" | number:i32 BE | (part_length:u32 BE | part)+`, with role-specific `number` and expected parts. The private snapshot and wire records share framing; distinguish their purpose by the explicit native call and validated state. The source uses pinned libsignal-client **0.110.0**, `KEMKeyType.KYBER_1024` for the Signal prekey, and its own protocol/address records. Do not relabel that dependency-specific enum as a proven interoperable FIPS-203 wire profile.

ICE is `49 43 45 01 | version:1 | kind:1..3 | carrier_flag:0 or 1 | reserved:0 | length:u32 BE | payload[length] | CRC32:u32 BE`. Payload length is 1–32,768. The CRC is a damage detector, **not** a cryptographic authenticity check. The secure message path still requires verified session state and libsignal authentication of the inner record. Optional OTRv3 is nested **within** the Signal session; it is not Rust FOT2, OTRv4, or a standalone OTR endpoint.

The existing four-second handshake carrier is stereo 48-kHz PCM16, 768,044 bytes, including `FSH2` fields and the signed Wave/prekey bytes in sample positions. The outer FrostWave identity uses ML-DSA-87 and the FrostAudio address layer uses ML-KEM-768 + X25519. A signed Wave with full public prekeys is not a pure fingerprint-reference carrier and signatures can be third-party verifiable. Native mono BPSK legacy sound keys are not that stereo carrier. Preserve existing Wave/identity recovery workflows. Do not assume that an Opus or AAC transcode retains exact sample bits.

The current five-minute-step 15-minute default is a message **view countdown**, not authenticated time-based ratchet rekey. Local end deletes local state; it does not yet implement authenticated remote `.destroy`. Existing session expiration gate and replay checks remain in force.

### Web FOTR1 key container

The selected web PCM decoder accepts mono PCM16 48 kHz, BPSK 1000 Hz (48 samples/bit, amplitude 16,000). It yields raw packet bytes, not a session stream. Packet:

```
"FOTR" | version=1 | KDF=1 | algorithm=1
| PBKDF2 iterations u32 BE | salt[16] | nonce[12] | AES-GCM ciphertext+16-byte tag
```

It is a passphrase-encrypted PKCS#8 classical ECDSA P-256 identity used for host/purpose-bound challenge signing. PBKDF2-SHA256 accepts 100,000–5,000,000 iterations (default 600,000). Header up to and including salt is AES-GCM additional authenticated data. It is **not** a PQ messaging session or an Android wallet-backup export.

This revision checks RIFF declared size, complete chunk header and payload/padding, a unique format before data, unique data, corresponding PCM byte-rate/block alignment, and full chunk walk. Valid ancillary chunks (including odd-length chunks with padding) remain readable. Malformed, ambiguous, truncated or trailing data fail closed; matching header or BPSK confidence is not authorization. Valid existing identity sound keys retain exactly their old bytes and passphrases; AES-GCM and PKCS#8 checks are required.

## 3. Canonical test vectors

`test-vectors/fotr-wire-v2.json` is canonical revision 1 (33 synthetic public hex fixtures). `fotr-wire-v2.tsv` is a byte-identical deterministic projection copied into all three repos to permit simple Java/Rust/Node test readers without a new production dependency. It contains no wallet secrets, genuine user's data, or real private ciphertexts.

Columns: fixture ID, candidate profile, whether it is one complete FOT2 transport frame, whether it is a raw ICE envelope, whether it is an Opus-flag ICE envelope, exact hex (`-` for empty). The LSG1 and FOTR1 synthetics are deliberately not authenticated exchanges/keys. Every synthetic fixture must fail the corresponding authenticated reader; valid native rounds are separately exercised using disposable test keys.

Integrity check from frost-qore:

```sh
python3 scripts/check-fotr-wire-vectors.py \
  ../FrozenOpus/test-vectors/fotr-wire-v2.tsv \
  ../FrostAIGPT/test-vectors/fotr-wire-v2.tsv
CARGO_BUILD_JOBS=1 cargo test --locked -p qoin-fotr -p fotrgate
```

From FrozenOpus, on a complete JDK 21:

```sh
bash tools/crypto-jvm.sh
bash tools/protocol-jvm.sh
```

From FrostAIGPT, Node 22+:

```sh
npm ci
npm run typecheck
npm test
```

The protocol vector consumer launches separately from APK-emulator classes and does not require any Android signer or device identity.

## 4. The shared FOT2 session

One session protocol, two suites. Everything in [Rust FOT2](#rust-fot2) above applies to both.

| | FOT2 | FOT7 |
|---|---|---|
| First 4 bytes | `46 4f 54 32` | `46 4f 54 37` |
| Key exchange | ML-KEM-1024 + X25519 | ML-KEM-768 + X25519 |
| Domain prefix | `FOTR2/` | `FOTR2-768/` |
| Used for | node to node | phone to node, where the spec asks for ML-KEM-768 |

- **No negotiation.** The key a client already holds for the server belongs to one suite, and that fixes the suite. Keys, fingerprints and frames of one never work in the other, so nobody in the middle can talk two sides down.
- **Code.** Rust: `crates/qoin-fotr/src/suite.rs`, built once per suite. Java: `crypto/Fot2.java` in FrozenOpus, on BouncyCastle 1.80.
- **Vectors.** `test-vectors/fot2-session.json` is the same file in both repositories. It was made by a third, separate implementation in Python, and covers key derivation, fingerprints, frames and padding for both suites.
- **Live test.** `tools/fot2-jvm.sh` in FrozenOpus also runs Java against this repository's `fot2-peer` example, each side as client and as server.

### Not done

These are in the [merge specification](wownero-frozenopus-spec.md) but not in the session yet:

- Rekeying on a timer (15 minutes by default, 24 hours at most). Keys change whenever the conversation changes direction, never by the clock.
- An authenticated `.destroy` that makes the other side erase the conversation.
- Keeping a session across an app restart.
- Use by the FrozenOpus chat screens, which still use libsignal (LSG1).
- Review by an outside cryptographer. This is a custom ratchet, and should stay marked experimental until one has looked at it.

There is no change to QOIN consensus or to existing identities.
