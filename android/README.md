# Qoin.me for Android

This directory is the Android client of Frostnote. It builds one application, dev.finux.qoin.genesis, and uses the mobile feature of crates/qoin-wallet (Frost-qore). It requests no network permission. It has no production genesis binding or funds support.

## Create and recover

Use Create wallet + QNA to generate five independent ML-DSA-65 keys inside the Rust library. The first three locks are for the first payout, next receive and change. The last two are for local birth and voice attestations. Both sign the same local identity with distinct role tags. The personal label is voluntaryistj.qoin.me. All five secrets share one password-encrypted backup, so birth authority is not independently isolated. Never use this preview for value.

This record is local only. Network code 1337 is proposed. It cannot claim a name, prove a person's identity or register on IceLynx. A future registry needs its own confirmed genesis binding, recovery policy and owner authorization. The birth and voice signatures are checked on open and restore. The wallet cannot sign arbitrary external requests.

Save a .qme file through the Android document picker. Select Drive for a cloud copy and verify it again after sync. Save a separate offline copy. Losing the password or all copies prevents recovery. Earlier QMEGEN01 backups remain restorable with their original three keys and no invented birth record. Existing wallets cannot be overwritten. No key material belongs in bug reports. Report the F code only.

## Storage and tests

QMEQNA03 (ML-DSA-87, suite 0x0104) is 33,846 bytes. The header starts with the 24-byte format, network and KDF prefix in mobile.rs, followed by a 16-byte random salt and 24-byte nonce. Argon2id version 19 uses 65536 KiB, three passes and one lane. XChaCha20-Poly1305 authenticates the entire header and encrypts five 4896-byte secret keys, a 32-byte random name salt and two 4627-byte signatures. The app reopens the output in memory, writes ciphertext to a temporary file in private app storage, syncs, verifies, renames and reads back. It uses no hard links or wallet staging in Rust.

The Java and JNI host tests run against the actual Rust library. The emulator build adds a test-only instrumentation class to exercise real app-private storage and UI generation, lock and unlock. The installable ARM64 package excludes instrumentation. The emulator does not exercise Drive, a physical phone, transactions or chain registration. The app uses FLAG_SECURE, so screenshots may appear black.

## Build

See the wallet-core job in .github/workflows/qoin-ci.yml for the pinned Rust version, exact cargo commands and Android linker options. Extract the corresponding frost-qore-wallet artifact into CORE_DIR with linux and arm64-v8a subdirectories. Set JAVA_HOME, ANDROID_JAR (API 35), NDK (LLVM bin directory), STORE (your private keystore path) and STORE_PASS from a private environment. Put build-tools 35 and JDK tools on PATH. Run bash android/tests/host.sh and bash android/build.sh from the repository root. Keep signing material outside Git. Use the same signing certificate for updates. The original disposable v1 preview certificate cannot be used in this build. Preserve and verify your original backup before changing installations.

## FrostQore settings

Offline is the default. Light, Pruned and Full are stored preferences only. No node starts, no blocks are downloaded and no network permission is requested. The storage figures refer to the app data volume. My.Qoin is the desktop wallet.
