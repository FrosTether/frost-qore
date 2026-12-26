# qoin-admin: the operator's controller

`qoin-admin` is a private control panel for one frost-qore node. It shows the
node's network, height, tip, issuance and chainwork; compares it with each
configured peer; checks that IceLynx is healthy; lists recent blocks; and looks
up a public lock (including Qoin.me's `QME1:M:1337:<lock>` form) or a
registered name. Its one write action is **Sync now**, which pulls a configured
peer's heavier chain into the node. The node validates every block exactly as
it does for its own peer follower.

It holds no keys and cannot mine, sign, move coins or change consensus rules.
FrostQoin gives operators no privileges, and this panel adds none.

## Run it

```sh
cargo build --release --locked -p qoin-admin
export QOIN_ADMIN_TOKEN="$(openssl rand -hex 24)"      # required, 24+ characters
export QOIN_PEERS=203.0.113.5:36001,198.51.100.7:36001  # optional, peers' public ports
export QOIN_ICELYNX=127.0.0.1:8088                      # optional, IceLynx web view
target/release/qoin-admin --http 127.0.0.1:8090 35534   # node's loopback RPC port
```

Open http://127.0.0.1:8090 and paste the token. From a shell:

```sh
qoin-admin status 35534          # node and peer summary
qoin-admin sync 35534 HOST:PORT  # pull a heavier chain from one peer
```

On a server, use `deploy/qoin-admin.service` and an SSH tunnel
(`ssh -L 8090:127.0.0.1:8090 server`).

## Safety rules

- The panel only binds loopback addresses and refuses `0.0.0.0` or a public IP.
  Do not publish it through a tunnel without an authenticating proxy in front.
- Every `/api/` route needs `Authorization: Bearer $QOIN_ADMIN_TOKEN`. The token
  is compared in constant time and kept in the browser tab's session storage.
- Sync only reaches peers listed in `QOIN_PEERS`, so the panel cannot be used to
  make the node connect to arbitrary hosts.
- QTST and QOIN-RC stay loopback only: the controller refuses to sync them from
  peers, matching the node's own rule.

## API

| Route | Method | Returns |
| --- | --- | --- |
| `/healthz` | GET | `ok` (no token) |
| `/api/overview` | GET | node status, peers with `ahead`/`behind`/`in sync`, IceLynx health |
| `/api/blocks?last=N` | GET | newest N blocks (at most 50) |
| `/api/lookup?q=LOCK_OR_NAME` | GET | owner, name, available and immature balance, coins |
| `/api/sync?peer=HOST:PORT` | POST | result of pulling from a configured peer |
