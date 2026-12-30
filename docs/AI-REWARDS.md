# Frozen AI node rewards (test chains only)

People who run Frozen AI can earn from the training part of each block: the
10% that the chain holds for AI trainers. This works only on a zero-value
GENESIS-TEST charter chain whose charter names five payout keys.

Nothing here lets the chain judge AI work. The chain still pays a held coin
only when three of the five payout keys sign the same payout (`payout.rs`).
What is new is a **reward sheet** (`crates/qoin-consensus/src/sheet.rs`): a
plan of who gets what from one Frozen AI round, which the key holders approve
one line at a time.

## One round

1. A checker writes a round with Frozen AI (`frozen reward round`). It names a
   recent block, the pinned model file, the pot in atoms and the training
   payout number to start at (`next=` in the node's `payouts` reply).
2. Runners answer the round's public questions on their own model
   (`frozen reward prove`) and send their claims before the deadline block.
3. After the deadline, each checker re-asks a few of every runner's questions
   (`frozen reward check`) and writes a `QOIN/AI-REWARDS/1` sheet.
4. Key holders compare sheets. Each runs, for every line in turn:

   ```sh
   qoinlocker approve-sheet PORT WALLET frozen-reward-sheet.txt approval.tx
   ```

   It signs the next unpaid line only. Mine the approval within three
   blocks. A line pays when three keys approve it.

## Rules the sheet keeps

- Training part only, 1 to 64 lines, no address twice, no zero amounts.
- Lines pay in order, starting at the sheet's `start`. If another payout
  takes one of its numbers, `approve-sheet` refuses the rest of the sheet,
  because the later lines would no longer match.
- Each line is a normal payout: it can't be more than the chain holds, and the
  coin it makes matures after 60 blocks.
- The node's `payouts` reply now adds `serial=` and `atoms=` to each paid line,
  so the tool can check earlier lines.

## Limits

- One spend per block, and each line needs three approvals, so a line takes
  at least three blocks (about 15 minutes). A batch payout would be a
  consensus change and is not part of this.
- Checkers decide which claims pass. Their sheets must match for three keys to
  agree; a checker whose machine judges differently simply gets outvoted.
- Test value only. Mainnet's issuance and payout rules are unchanged.
