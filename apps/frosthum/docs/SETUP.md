# Connecting mQoin to a FrostQore test node

One command at a time. Each step says what it does. Use a trusted Linux machine with a built FrostQore (`qoin-node`, `icelynx`, `frostweaver`, `qoinlocker` on your PATH). The node RPC must stay on 127.0.0.1.

1. Start the listener with real blocks (replace PORT with your node's RPC port):

   ```sh
   MQOIN_NODE_PORT=PORT python3 apps/frosthum/server/listen_server.py
   ```

2. To let this machine mine from the app, stop step 1 and start it this way instead:

   ```sh
   MQOIN_NODE_PORT=PORT MQOIN_MINER=1 python3 apps/frosthum/server/listen_server.py
   ```

   Mining can only be started from a browser on the same machine.

3. Listeners are paid by the chain itself, not by this server. Start the gateway on an OM-REHEARSAL node so shares mined while someone listens reach it:

   ```sh
   MQOIN_NODE_PORT=PORT MQOIN_GATE_PORT=47110 MQOIN_SEALER=1 python3 apps/frosthum/server/listen_server.py
   ```

There is no payer wallet and no fixed payout: each block's coins are split by consensus, 80% across the shares of the last 12 blocks and 20% to verifier nodes.
