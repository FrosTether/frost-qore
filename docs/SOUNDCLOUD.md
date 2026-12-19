# Optional identity and SoundCloud tools

These tools run separately from consensus. No SoundCloud login or upload was performed by the builder. The default reference is voluntaryistj.qoin.me, 741 Hz, https://soundcloud.com/dotonion-690287308/voluntaryistj-qoin-me. The carrier is an identity preference only. The original file's frequencies come from its block ID.

Run from an installation or build directory.

```bash
export PATH="$PWD/bin:$PWD/target/release:$PATH"
python3 scripts/soundcloud.py original.wav --metadata association.json
IDENTITY=$(qoin-identity new music.identity)
qoin-identity sign music.identity association.json association.sig
qoin-identity verify "$IDENTITY" association.json association.sig
```

Keep the identity key and password private. An encrypted identity key is distinct from a wallet file. The detached proof contains the public identity key and an ML-DSA-65 signature on SHA3-256(QOIN_TRACK_ASSOCIATION_V2 || exact JSON bytes). Pin the printed identity independently. A signature authenticates the keyholder's claim only. It does not register a name, prove account ownership to a third party, or show that a stream preserves the WAV. Check the lossless file with --verify followed by the expected SHA3-256. Never put a password, key, token or private sharing URL in an association.

Optional live client, unverified against a real account. Register your own app with callback http://127.0.0.1:38991/callback. Run scripts/soundcloud.py with the original path and --client-id followed by the public ID. The tool opens a browser, validates random state, uses PKCE S256 and prompts for your own app secret locally. No secret is distributed with the app. It resolves the reference URL or the URL given with --url, and compares the owner with /me. --metadata writes a new file. No automatic upload occurs. A private upload requires --upload-private, --verify with the expected file hash, and explicit local confirmation. The tool checks the local bytes only. It cannot certify a provider's stored original. Use --disconnect to authorize an explicit app disconnection. No token is saved across runs. Python memory and browser history cannot be guaranteed free of residual data.

API reference https://developers.soundcloud.com/docs/api/guide
