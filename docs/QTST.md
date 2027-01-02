# QTST private development network

Use only disposable test credentials on a trusted Linux computer. Local ports accept unauthenticated requests. Both nodes run on this computer. No real funds, public peers or unattended mining.

## QTST v5 round

Start both loopback nodes with bash start.sh. Each node has one in-memory round. Node restart drops unfinished work. Each accepted block pays the scheduled subsidy plus validated fees. The first block follows exactly the same phases as later blocks.

1. A template fixes the parent, height, scheduled settlement timestamp, miner lock, target, amount and optional transaction. The timestamp is the node start time plus 300 seconds. No coins are issued here.
2. Part A generates 150 seconds of stereo 48 kHz signed 16-bit PCM in paced one-second segments. The seed is SHA3-256 over QTST_WAVE_V4, the network ID, parent, height, timestamp, compact target and original reward/transaction root. Header integers are little endian. The seed is independent of the solution.
3. After 150 monotonic seconds, the node independently regenerates the first 7,200,000 frames and checks their SHA3-256 digest. It returns 32 fresh random bytes from the operating system, included between the payout and optional payment. The header commitment is SHA3-256 of QTST_PART_A_V4, wave seed, first-half PCM digest and those bytes. This is a public hash puzzle. There is no encrypted spend key or secret amount.
4. Part B generates frames 7,200,000 through 14,399,999 with continuous body oscillator phases until the outgoing 40 Hz sync. The miner searches for a RandomX nonce on the committed header. If it finds one early, it holds the solution until the end. If no solution is found the round fails without issuance.
5. The originating node requires a second 150 monotonic seconds, a matching Part B digest, the same template except for nonce, and a valid proof. Only then can it create a local receipt and credit the winning chain. A relay requires an existing shared receipt. Nodes replay the header, amount, Part A commitment and proof. The second-half digest is checked locally during settlement and is not a separate field in the stored block. Timing is measured in the local lab. Other machines cannot independently prove elapsed computation or audio playback.

The 300-second track consists of 4 s incoming sync, 73 s delta mixing, 73 s theta/alpha transition, 146 s alpha mastering, and 4 s outgoing sync. Both sync segments are identical across all seeds; genesis has no parent to check. The sync is reproducible and never substitutes for parent hashes or RandomX.

## Wave export

IceLynx displays the accepted block and exports the exact deterministic WAV. On the command line use bin/icelynx 38471 0, then pass the wave_seed hex value to bin/qoin-tape-b followed by a new WAV filename. Use python3 scripts/check-wave.py BLOCK_FILE FILE.wav to check the Part A commitment. A block ID and a wave seed serve different roles.

## Timing and limits

Every noninitial header must follow its parent by at least 300 seconds. No future timestamp is accepted. ASERT still uses 300 s nominal spacing. Each node records in its own store when it admitted a block. Its own mining round must wait 300 seconds from the time recorded for the parent. A block from elsewhere is judged by its bytes and by its header time, which must not be ahead of this node's clock; nodes share no files. So the local wait is a rule a modified node can skip, and the header spacing and proof of work are what every node checks. Local RPC is unauthenticated. Use one trusted user only. QTST v5 is not a public consensus protocol.

## Rules
 
QTST also accepts one signed name registration in place of a payment. See [QOIN-ME.md](QOIN-ME.md). Upgrade both nodes together.

* Fixed zero-issuance parent ID 6734032ba93a362e5096ed46eeea6fe90bf02e30fe8b12f443d9aca692c3a530. Each run mines its own height zero. This is a network identifier, not a shared mined genesis. QTST uses its own header magic and network seed, the existing QDEV loopback frame and the single 13.37013370 emission schedule (v4 used 13.37082420 and is retired). Minimum timestamp 1797465600 UTC. The time of the first mined block anchors that history.
* Heights zero and one use 0x201fffff. For candidate height h >= 2, ASERT uses the parent time minus height-zero time and h−1 expected intervals of 300 seconds with a 172800-second half-life. Clamp to 2^224 through 0x7fffff shifted left 232 bits. Encode the positive target as a canonical byte count and 23-bit mantissa rounded down. Nodes independently check the exact encoding, proof and cumulative sum of floor(2^256 / (target+1)). Lower tip ID breaks ties.
* QTST adds a 32-byte anchor immediately after the suite, for a 5,375-byte payment. Sign SHA3-256(QTST_TX_V1 || anchor || network || suite || input || recipient || amount || fee || public key) using the existing ML-DSA-65 context. The anchor must be one of the last three parent IDs on the candidate history. A payment signed at height H can enter H+1 through H+3. If H is orphaned the payment cannot enter that replacement history unless the anchor returns. Competing descendants sharing the anchor can still include the same transaction. Expiry depends on chain height, never wall time. No secret is derived from public block data. The wallet key and backup remain stable. A compromised key can still create fresh signatures.
* Lab limits remain one payment per block and automatic local relay. Nodes no longer stop at 512 blocks. No throughput guarantee, timestamp adversary evaluation, independent crypto audit, authenticated remote networking or public activation.
