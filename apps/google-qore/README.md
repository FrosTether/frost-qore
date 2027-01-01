# Google-Qore

Open [index.html](index.html) locally in a browser. The simulator runs offline and needs no account or build step. To run the optional Python export, install Cirq in your Python environment and run `python google_qore.py` from your download directory.

Choose a preset and press **Run shots**. For the Bell pair, only 00 and 11 should appear. For Opposite, only 01 and 10 should appear. Independent gives four equally likely outcomes. Reset to 00 gives only 00. Counts fluctuate with each batch.

The page uses dark text on white with large buttons, so it reads well on a phone. The left bit of each outcome is q0.

To check the math, run `node --test google-qore.test.mjs` in this folder. It needs Node 22 and nothing else.

This educational app has no connection to wallet keys, consensus, mining, or the source of randomness used by the node.

## Source history

Imported unchanged from [FrosTether/google-qore](https://github.com/FrosTether/google-qore/blob/e6d8aea1c099d80494769fddb884ee51c40c5502/index.html). Both `main` and `dot/frostbox-gtl-integration` pointed to that revision at import. Maintain the simulator here alongside [Temporal Beacon](../temporal-portal/).
