# Frostwavez practice rounds

`apps/frostwavez` tries Jacob's round design on one computer. The coins are worth nothing. It is its own program with its own network name (`FROSTWAVEZ/PRACTICE/1`): it doesn't touch the node, consensus, QTST, OM-REHEARSAL or any QOIN rule, and nothing here is a mainnet decision.

```sh
cargo build --release -p frostwavez
target/release/frostwavez mine 3          # three rounds, about 10 s each, needs the internet for drand
target/release/frostwavez verify --online # check every round again from the file
target/release/frostwavez wav 0 round0.wav
target/release/frostwavez key round0.wav  # read the next key back out of the last 4 seconds
```

Rounds are kept in `~/.local/share/finux-qoin/frostwavez/rounds.jsonl` (`FROSTWAVEZ_DIR` moves it). `secrets.json` beside it holds the six practice devices' secrets.

## A round

| Part | What the program does |
|---|---|
| The dodecahedron | The block height turns it one face per block. Twelve faces of five minutes are one hour. Face 1 is Aries. |
| The tone | Each face plays one of the nine solfeggio tones. The last three signs share the first three tones. |
| A device's sign | The device's first public key falls on one of the twelve signs. Its sign adds a quiet second voice to its own side of the tape. It never changes its odds. No MAC address or birth date is used. |
| The quorum | Six seats weighing 4, 8, 15, 16, 23 and 42, which is 108. A seat's weight is its share of the mining tries. |
| The beat | Seats 4 and 8 play 4 Hz, 15 and 16 play 7.83 Hz, 23 and 42 play 11.11 Hz. |
| VIRGO's number | VIRGO takes 32 bytes from the operating system and shows only their fingerprint, with the number of a drand round that doesn't exist yet. |
| The watchers | Every seat signs the fingerprint with ML-DSA-87. A round needs 72 of the 108 weight. From then on VIRGO can't change its number without being caught. |
| The future | When the drand round comes out, VIRGO shows its number. If it won't, the round goes on with drand alone, so VIRGO can't stop a round it doesn't like. |
| Two slits | Both numbers and a device's birth lock make that device's own five minutes: 148 s of Tape A, 148 s of Tape B, 4 s of key. Tape A has the round's tone on the left and the device's tone on the right. Tape B swaps the ears. Neither side holds the beat; it only exists when both reach one listener. |
| The race | Every try joins one second of Tape A and one of Tape B before RandomX v2, so a try needs both tapes and nobody else's tape works. The first valid try wins the whole reward, 13.37013370. Who wins is decided by work, not by a draw. |
| The rotating key | The winner's next key is made from its secret and all of its Tape A. The block is signed with the old key and names the lock of the new one. The last 4 seconds of the track play that lock as 64 tones. It is the public half only: the tape can be rebuilt by anyone, so a private key must never be played. |

## What this practice version does not show

- **One computer plays everything.** It is VIRGO, all six watchers and all six miners, so it proves the checks work, not that six people kept each other honest.
- **The race is taken in turns.** The six seats try in a fixed order by weight. Nobody is racing against a clock.
- **Seats are not earned yet.** Your own seat comes from a short speed test on this computer, with cut-offs picked for practice. A real version must give seats by work the chain has checked.
- **drand is compared, not proven.** `verify --online` checks each drand signature against what drand published. It doesn't check the BLS signature itself, so someone offline must trust the file.
- **Not in yet:** Bitcoin Cash height, pink noise and ice.finux.tech sounds, a tenth tone, SoundCloud or passwordless sign-in, and the Temporal Beacon's own stamps.
- **A person is still a key.** Nothing here can show that a seat is one person, or that anyone listened.
