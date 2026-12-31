# CookAIe audit snapshots

CookAIe is maintained in [FrosTether/FINP](https://github.com/FrosTether/FINP/tree/claude/cookaie-launch/cookaie). The live service is https://cook.finux.tech/. Keep restaurant operation and billing outside the FrostQoin consensus and wallet code.

The proposed CookAIe manager export uses the `cook-snapshot-v1` JSON format and the SHA-256 of the exact UTF-8 file. Save the digest independently. The export contains private restaurant operations. Keep it local or provide it privately to the authorized auditor. Never commit the export to Git or publish it on-chain.

After obtaining an export and its independently recorded digest:

```sh
python3 tools/cook_audit.py /private/path/snapshot.json EXPECTED_SHA256
python3 -m unittest discover -s tools -p test_cook_audit.py
```

A matching digest verifies the file against the supplied fingerprint. It does not verify origin, timing, missing transactions, or underlying sales accuracy. A digest from the same untrusted source as the snapshot is insufficient to detect intentional replacement. For a complete audit trail, reconcile source payment and inventory records with authenticated append-only events and independently retained signed checkpoints.

No network requests, consensus changes, or wallet access are required by this verifier.
