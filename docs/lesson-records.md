# Lesson records

A lesson record puts the id of a signed FrostWAIV lesson pack on the chain, so
anyone can check that the owner approved a pack and when.

- A record is a zero-value payment with `input = lesson_input()`
  (SHA3 of `QOIN/LESSON/1`), `recipient = pack id`, `amount = 0`, `fee = 0`.
- It is signed with ML-DSA-65 under the domain `QOIN_LESSON_V1` and anchored to
  one of the last three blocks, like a name registration.
- The signing wallet must already own a `name.qoin.me` handle.
- Each pack id can be recorded once. The chain keeps the signer's lock and the
  block height.
- Records are on for QDEV and QTST only. QOIN, OM and the rehearsal reject them,
  so their rules are unchanged.

Commands:

```
qoinlocker record-lesson PORT WALLET PACK_ID TX   # sign a record, then mine TX
qoinlocker lesson PORT PACK_ID                     # signer=... height=...
```

Node command (public): `lesson PACK_ID`.
