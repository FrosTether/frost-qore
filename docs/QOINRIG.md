# QOINrig · local FrostQore + IceLynxer + optional Frozen AI
QOINrig is the combined node/AI architecture. The shared IceLynxer visual
displays the actual canonical 300-second waveform and read-only observer
status. The visual is not a standalone miner, wallet or consensus engine.

The local Ubuntu launcher starts an existing compiled `qoin-node` on the
distinct, zero-value OM-REHEARSAL network and `icelynx --http` on loopback.
It never injects a production genesis, mines, shares wallet keys, binds a
public port or edits existing mainnet storage. Use a separate data directory.
The node and replaying explorer are separate processes; the browser serves
`/icelynxer` and only fetches chain status when explicitly requested.

Optional local AI: the separately reviewed Frozen AI sample-only worker needs
an already running local OpenAI-compatible model backend and a previously
pinned model artifact. Enable explicitly with ICELYNXER_AI_ENABLE=yes and
ICELYNXER_AI_HOME, ICELYNXER_AI_MODEL_FILE, ICELYNXER_AI_MODEL_NAME,
ICELYNXER_AI_BACKEND. Worker port defaults to loopback 8724; it reads only
the local rehearsal node status. No private chat or training jobs or rewards.
Do not use an untrusted or automatically downloaded model. The FrostQore
consensus engine and AI are independent; CPU benchmarks are not proof of work.
The current Xbox UWP companion is an observer, not an Xbox consensus validator.
