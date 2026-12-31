# SINE4 v3: a wallet in four seconds of sound

Every wallet is made under a solfeggio its owner picks (174, 285, 396, 417, 528, 639, 741, 852 or 963 Hz). That tone opens the wallet's sounds and its index is the first byte of each. It is a choice, not a source of randomness: the key still comes from the device's random generator.

48 kHz, stereo, 16-bit PCM WAV, 192,000 frames (4.000 s). Any sample rate decodes.

| Time | Content |
| --- | --- |
| 0.00–0.25 s | The wallet's solfeggio tone |
| 0.30 s on | Slots of 90 ms: 70 ms of three tones (5 ms ramps), then 20 ms of silence |

Each slot carries three nibbles n, one per band, at 1000 + 100·n, 3000 + 100·n and 5000 + 100·n Hz, in the order high nibble, low nibble of each byte. The bytes end with SHA3-256(domain ‖ bytes)[0..4]. The right channel repeats every tone 40 Hz higher, a 40 Hz binaural beat. Decoders read the left channel, measure each slot with the Goertzel method from +10 ms to +60 ms, and accept a result only when the check matches. A decoder that fails at the start of the file scores all nine solfeggio tones across the whole file, so the sound can sit after silence or at the end of a song.

## Key sound (53 bytes, domain `MQOIN_SINE4_KEY_V3`, 38 slots)

| Bytes | Content |
| --- | --- |
| 0 | Solfeggio index, 0–8 |
| 1–16 | Random salt |
| 17–48 | ML-DSA-87 seed ξ XOR k[0..32] |
| 49–52 | SHA3-256(k[32..64] ‖ tone ‖ salt ‖ locked seed)[0..4], so a wrong phrase is refused |

k = Argon2id(phrase, salt, t = 3, m = 64 MiB, p = 1, 64 bytes), the cost FrostQore wallets use.

The phrase is 25 words from the BIP-39 English list: 24 random words (264 bits) and a check word, WORDS[(SHA3-256("MQOIN_PHRASE_V1:" ‖ the 24 words joined by spaces)[0..2] as a big-endian number) mod 2048]. The app and `sinewallet` make the phrase; people do not choose it, so the lock is as strong as the key.

## Address sound (33 bytes, domain `MQOIN_SINE4_ADDR_V3`, 25 slots)

The solfeggio index, then the FrostQore owner lock SHA3-256("QOIN_LOCK_V2" ‖ 0x0104 ‖ ML-DSA-87 public key). Suite 0x0104 is ML-DSA-87; FrostQore's 0x0101 is ML-DSA-65.

Test vector: seed 32 × 0x07 gives address `f53555218a42f622aed4c128ec16acc3f863233f8bf8744433cff1d1cb568f90`.

## Song backup

The song, one second of silence, then the key sound. `tests/lossy-song.mjs` encodes such a song as MP3 (128 and 64 kb/s), Opus (64 and 32 kb/s) and AAC (128 kb/s), decodes it again and unlocks it. All pass.
