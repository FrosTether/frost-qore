# Solfeggio on every mint (OM-REHEARSAL)

A FrostHum wallet is made under one of nine solfeggio tones (174, 285, 396, 417, 528, 639, 741, 852, 963 Hz), chosen by its owner. The key itself still comes from the device's secure random source; the tone is recorded, never used as key material.

On OM-REHEARSAL each share and each block's winner carry a tone byte (index 0 to 8):

* A share's tone is part of its RandomX challenge (`QOIN/SHARE/2`), so it is fixed by the work and can't be changed later.
* The winner's tone is part of the block root (`QOIN/TONE/1`).
* Blocks and shares with no tone, or a tone outside the nine, are refused. Other networks carry no tone.

The chain records the tone a miner names; it can't check it against the address, because the address commits only to the key. The FrostHum gateway passes a share only when its tone matches the one the owner's app reported.

Commands: `frostweaver HOST:PORT LOCK --share HZ`, and `QOIN_TONE=HZ frostweaver PORT LOCK 1` for a block round. `icelynx PORT HEIGHT` shows `tone=528Hz`.
