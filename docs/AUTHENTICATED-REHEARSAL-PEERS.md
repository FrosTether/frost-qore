# Authenticated rehearsal peer following (internal)

This is an opt-in **loopback-only OM-REHEARSAL** path. It uses the existing
FOT2 hybrid handshake and first authenticated message; no new cryptographic
scheme, consensus rule, network ID or genesis is introduced. FOT2 has not had
independent external security review. Do not expose it as production peer
transport. QOIN-RC and QTST remain blocked from remote peers.

## Setup for two disposable local nodes

Use separate identity files and separate data roots. Identity files are
created only via this explicit command, with mode 0600 and no overwrite.
Their printed 32-hex fingerprints are public pins, **not wallet keys**.

```sh
fotrgate --init-rehearsal-identity /path/to/test-A.key
fotrgate --init-rehearsal-identity /path/to/test-B.key
```

Start a local OM-REHEARSAL node A using its existing isolated data and
loopback RPC port (e.g. 47301); set its explicit rehearsal identity even
if it has no outgoing peers. This disables any unauthenticated public port.
Start its restricted gateway with B's independently checked fingerprint:

```sh
QOIN_REHEARSAL_IDENTITY=/path/to/test-A.key \
qoin-node /path/to/test-A-data 47301 OM-REHEARSAL
```

```sh
fotrgate --rehearsal /path/to/test-A.key 127.0.0.1:47311 47301 'REPLACE_WITH_B_FINGERPRINT'
```

Node B can follow only that pinned, mutually authenticated loopback peer:

```sh
QOIN_REHEARSAL_IDENTITY=/path/to/test-B.key \
QOIN_PEERS='fotr://127.0.0.1:47311#<A-fingerprint>' \
qoin-node /path/to/test-B-data 47302 OM-REHEARSAL
```

The new mode rejects missing/invalid identities, non-loopback or unpinned
peers, other networks, and any configured public port. It never downgrades
to anonymous or plaintext RPC. To follow in the opposite direction,
independently provision B's gateway pinned to A. Do not share identities.

Gateway authentication is complete only after the client's first valid
encrypted request. An anonymous or non-allowlisted client cannot contact
the upstream. The gate accepts exactly `status`, `get N` (0 through 511),
and `pool`. It verifies the upstream status identifies OM-REHEARSAL before
forwarding reads, and the follower revalidates each imported block and proof
with the existing consensus path. Mutation commands, mining phase commands,
wallet RPC and arbitrary forwarding are deliberately unavailable. The
gateway limits simultaneous handshakes to 16 and uses existing bounded
frames and connection read/write timeouts.

Existing local/plain QDEV software and legacy fOTR addresses retain their
old behavior. The **legacy** `fotrgate IDENTITY_FILE LISTEN_ADDR UPSTREAM_PORT`
does not require a client key and can forward arbitrary upstream commands;
never expose that legacy mode to untrusted clients. It is not the restricted
rehearsal gate described here.

For isolated two-process regression after building release binaries:

```sh
python3 scripts/test-auth-rehearsal.py target/release
```

This creates disposable identities, copies a fixed zero-value OM-REHEARSAL
block fixture to node A, confirms node B starts empty and independently
accepts the same block via the pinned mutual gate, verifies restart, and
checks unauthorized clients, wrong pins and wrong upstream networks fail.
A separate shorter/harder fork overtakes a longer/softer fork through the
same authenticated path; read-only audit and restart retain fork records.
The fixture exists solely in the test harness and is never a production
genesis or a real-funds allocation. Rust tests exercise first-frame
authentication and recorded-frame replay rejection across fresh sessions.

Remaining work: independently reviewed production protocol and secure
remote deployment, scalable durable state, peer discovery and rate controls,
production-network reorg/matured-payment checks over authenticated transport, and
explicit charter/activation approval. This loopback-only path does not
clear the production peer activation blocker.
