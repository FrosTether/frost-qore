# Key recovery

A spending or payout key can name one offline recovery key. If the spending key is stolen, or ML-DSA ever breaks, the recovery key replaces it with a new key. The chain enforces this on every anchored network: QTST, the charter test chains, OM, OM-REHEARSAL and QOIN mainnet.

## How it works

1. **Make the recovery key offline.** `qoinlocker new-recovery recovery-1.key` makes an SLH-DSA-SHAKE-192s key, a hash-based suite that doesn't rely on lattices like ML-DSA does. It prints the key's lock (address).
2. **Name it once.** `qoinlocker guard PORT WALLET RECOVERY_LOCK guard.tx` makes a guard record, signed by the spending or payout key. Mine it within three blocks. A key can name one recovery key, once, and can never change it. A stolen spending key therefore can't swap it.
3. **Replace the key if you need to.** `qoinlocker recover PORT recovery-1.key OLD_LOCK NEW_LOCK recover.tx`, signed by the recovery key. Mine it within three blocks. From the next block on:
   - the old key can't spend, name a guard or approve payouts;
   - the old key's coins and their change belong to the new key;
   - a payout key's role passes to the new key, and its standing approvals stop counting.

A recovery record is about 16.4 KB, so the largest block is now 20,480 bytes (it was 10,240).

## What it can't do

- It can't undo a spend the thief already made. Name the recovery key before the spending key holds anything.
- Whoever holds the recovery key has the last word over that key. Keep it offline and apart from the spending key.
- A lock can be replaced once. The new key can name its own recovery key afterwards, with its own guard.
- The new key can't be one that already holds a payout role, so one key never counts twice toward 2 of 3.
- Qoin.me names and lesson records stay with the old key.

## Tests

`cargo test -p qoin-consensus recovery` covers spend recovery. The charter chain test (`charter_genesis_and_invites`) covers a payout key handing over its role.
