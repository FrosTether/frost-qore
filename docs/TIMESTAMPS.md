# Block timestamps

How FrostQore stops anyone from backdating or future-dating blocks. Test chains only;
nothing here has been switched on for a live chain.

## The rules

| Rule | Where | Networks |
| --- | --- | --- |
| A block is at least 300 s after its parent | consensus (`check_spacing`) | phased: QTST, QOIN-RC, OM, OM-REHEARSAL, GENESIS-TEST |
| A block is never earlier than its parent | consensus (`transition`) | all |
| Genesis is no earlier than 2026-12-17 00:00 UTC (`GENESIS_FLOOR`) | consensus (`transition`) | phased |
| Genesis is no earlier than its charter's `not-before` | consensus | GENESIS-TEST |
| No timestamp after 9999-12-31 (`MAX_TIMESTAMP`) | consensus (`transition`) | all |
| A new block is not ahead of the receiving node's own clock | node admission (`check_clock`) | phased: 0 s, dev: 120 s |

## Why each rule is there

- **300-second spacing.** Each block's time must move forward by at least the
  target spacing, so a miner can never stamp a block earlier than the one before it.
  This is stronger than Bitcoin's median-time-past rule, which only says "later
  than the middle of the last 11 blocks", so FrostQore does not need that rule.
- **Genesis floor.** Difficulty (ASERT) compares every block's time with genesis.
  Before this change OM-REHEARSAL and OM accepted any genesis time, even 1970. A
  backdated genesis makes the chain look decades behind schedule, so difficulty
  drops to its easiest and stays there. The floor is the QTST launch time, which
  every existing genesis (QOIN-RC, the rehearsal fixture) is already after.
- **Upper bound.** A timestamp past what the difficulty math can hold would make
  every following block fail with "time overflow", leaving the chain stuck. The
  cap sits far beyond any real date, so it never affects normal mining.
- **Own clock only.** Some coins shift their clock by the median of what peers
  report. That lets a group of peers drag a node's clock, so FrostQore uses only
  the node's own clock. Bitcoin Core dropped peer clock adjustment for the same reason.
- **No clock check on reload.** A node reloads its saved blocks even if its clock
  is wrong at startup (for example a phone that boots before it gets network
  time). Those blocks were checked when they first arrived.

## Open questions

- **Difficulty only goes down.** Because no block may come sooner than 300 s,
  the chain can never get ahead of ASERT's schedule. Any slow stretch, or a
  miner simply stopping for a while, makes difficulty easier for good: two days
  of total delay halves it, and it never climbs back. Fixing this means letting
  blocks catch up (for example "never ahead of genesis + 300 s × height" instead
  of "300 s after the parent"), which changes the 300-second reward rule. Not
  changed here.
- **Zero clock tolerance.** On phased networks a block even one second ahead of
  a peer's clock is refused, and it is not retried later. Honest miners whose
  clocks run a little fast can lose blocks. A small hold-and-retry queue would
  fix this without ever accepting a future block. Not changed here.
- **Dev networks** (fixed difficulty, not phased) still allow equal timestamps.
  Their times do not feed difficulty, so this was left alone.
