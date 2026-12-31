# Origins: where FrostQore came from

FrostQore didn't start here. It started on a phone.

## Finux, January 2026

On **January 22, 2026**, Jacob T. Frost made a repository called **Finux**, first named FrostOS: a mobile operating system layer for Android, written in Python with Kivy. Over the next eleven months it grew to **811 commits** and about 600 files, most of them Python, with shell scripts, Java for Android, Solidity contracts and a stack of notes and plans.

Finux is where the Frost ecosystem's ideas first showed up, many of them as a single file:

- **Virgo:** Finux's heart was the "Virgo Adaptive Kernel", a CPU governor that ran the phone by how hot it was rather than how busy. The name came back on December 30, 2026, as the new name for the Liberty AI app.
- **FrostChain and Frostcoin:** the first ledger and coin, with `FrostMaster.py` meant to tie the phone's heat sensors to mining ("Proof of Thermal Work"). It stayed an idea. FrostQore mines with RandomX, and heat plays no part in issuance.
- **Wallets and payments:** `GraysonsWallet.html`, `FrostWalletActivity.java`, `FrostPay.md`.
- **Protocols:** early pages for FOTA (`FOTA.html`, `fota/`) and fOTR (`FOTR.html`), the encrypted chat protocol that FrostQore now carries in `crates/qoin-fotr`.
- **AI:** `FAI/`, `Frost.FAM`, `Frost.ai` and `virgo-local/`, the first tries at the Frost AI that became Frozen AI.
- **Games:** `FrostGames-suite/` and the FrostMines and FrostCrush contracts.

## FrostQore, December 2026

On **December 19, 2026**, the FrostQore suite (node, FrostWeaver miner, Qoin.me wallet, IceLynx observer) moved into this repository from Frostnote, and it has been the one source for new Qoin work since. The older outlines (FrostChain-core, FEX, Frost-ledher, FrostMines) are still kept in Finux under `docs/legacy-repositories/`.

## What's in this folder

[`finux/`](finux/) is a copy of Finux as it stood at commit [`a3e4ad7`](https://github.com/FrosTether/Finux/tree/a3e4ad724754f4686e10368af4a3dd59763a1663) (December 28, 2026), kept as it was, unedited. Its full history of 811 commits stays in [FrosTether/Finux](https://github.com/FrosTether/Finux).

- **For reading only:** nothing here is built, tested or shipped with FrostQore, and none of it is a launch recipe. The rules in the main README and `crates/` decide how QOIN works.
- **Its own license:** the Finux code keeps its own license, GNU GPL v3 ([`finux/LICENSE`](finux/LICENSE)). The rest of FrostQore stays under the Clear BSD License.
