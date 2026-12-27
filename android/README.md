# Qoin.me for Android

This directory is the Android client of Frostnote. It builds one application, dev.finux.qoin.genesis, and uses the mobile feature of crates/qoin-wallet (Frost-qore). It requests no network permission. It has no production genesis binding or funds support.

## Create and recover

Use Create with this phone or Create with a passphrase to generate five independent ML-DSA-65 keys inside the Rust library. The first three locks are for the first payout, next receive and change. The last two are for local birth and voice attestations. Both sign the same local identity with distinct role tags. The personal label is voluntaryistj.qoin.me. All five secrets share one password-encrypted backup, so birth authority is not independently isolated. Never use this preview for value.

This record is local only. Network code 1337 is proposed. It cannot claim a name, prove a person's identity or register on IceLynx. A future registry needs its own confirmed genesis binding, recovery policy and owner authorization. The birth and voice signatures are checked on open and restore. The wallet cannot sign arbitrary external requests.

Save a .qme file through the Android document picker. Select Drive for a cloud copy and verify it again after sync. Save a separate offline copy. Losing the password or all copies prevents recovery. Earlier QMEGEN01 backups remain restorable with their original three keys and no invented birth record. Existing wallets cannot be overwritten. No key material belongs in bug reports. Report the F code only.

## Phone key: no passphrase, seed words or account

Create with this phone makes a random 256-bit wallet password. Nobody types or remembers it. Two copies exist:

- On the phone, sealed in phone.key by an AES-256-GCM key made in the Android Keystore (StrongBox when the phone has it). That key can't be exported, and every use needs a fresh check: a strong fingerprint or face if one is enrolled, otherwise the screen lock.
- In the Recovery Key, a one-line .qkey text file: QMEKEY1, 64 hex digits and a 4-digit check. The save dialog asks for local storage only, so it doesn't land in the same cloud drive as the .qme backup.

No server, Google account or Apple account takes part unless you choose the account backup below. This is not a synced passkey: those are normally restored through the account that syncs them, which would bring back the dependency this avoids.

What happens when something is lost:

| Lost | Result |
| --- | --- |
| The phone | Restore the .qme backup with the Recovery Key file on another phone, then set up phone unlock there |
| Fingerprints changed or screen lock removed | Android erases the phone key. Unlock with the Recovery Key file and set phone unlock up again |
| The Recovery Key file only | Unlock with the phone and save it again |
| The phone and either file | The wallet is gone. Nobody can reset it |

Anyone holding both files can open the wallet, so keep them apart. The app hides the wallet's address until both are saved. The .qme format is unchanged: the Recovery Key line is the wallet's password. A passphrase wallet can also turn on phone unlock, which seals the passphrase the same way.

### Optional account backup

Back up to an account is off unless the owner picks it, and only appears for a passwordless wallet once the Recovery Key and .qme backup are saved. It writes one .qacct file, holding both the Recovery Key and the encrypted wallet, to Google Drive or any storage app on the phone. Restore from Drive or device recognises it and needs nothing else.

Sign-in happens inside the storage app through Android's document picker. Qoin.me has no OAuth client, gets no token and never learns which account was used. The cost is trust: whoever gets into that account, including its provider, can open the wallet. Use two-step sign-in, and keep the other two files in case the account is lost. To undo it, delete the file and empty the account's trash.

## Storage and tests

QMEQNA03 (ML-DSA-87, suite 0x0104) is 33,846 bytes. The header starts with the 24-byte format, network and KDF prefix in mobile.rs, followed by a 16-byte random salt and 24-byte nonce. Argon2id version 19 uses 65536 KiB, three passes and one lane. XChaCha20-Poly1305 authenticates the entire header and encrypts five 4896-byte secret keys, a 32-byte random name salt and two 4627-byte signatures. The app reopens the output in memory, writes ciphertext to a temporary file in private app storage, syncs, verifies, renames and reads back. It uses no hard links or wallet staging in Rust.

The Java and JNI host tests run against the actual Rust library. The emulator build adds a test-only instrumentation class to exercise real app-private storage and UI generation, lock and unlock. The installable ARM64 package excludes instrumentation. The emulator does not exercise Drive, a physical phone, transactions or chain registration. The app uses FLAG_SECURE, so screenshots may appear black.

## Build

See the wallet-core job in .github/workflows/qoin-ci.yml for the pinned Rust version, exact cargo commands and Android linker options. Extract the corresponding frost-qore-wallet artifact into CORE_DIR with linux and arm64-v8a subdirectories. Set JAVA_HOME, ANDROID_JAR (API 35), NDK (LLVM bin directory), STORE (your private keystore path) and STORE_PASS from a private environment. Put build-tools 35 and JDK tools on PATH. Run bash android/tests/host.sh and bash android/build.sh from the repository root. Keep signing material outside Git. Use the same signing certificate for updates. The original disposable v1 preview certificate cannot be used in this build. Preserve and verify your original backup before changing installations.

## FrostQore settings

Offline is the default. Light, Pruned and Full are stored preferences only. No node starts, no blocks are downloaded and no network permission is requested. The storage figures refer to the app data volume. My.Qoin is the desktop wallet.
