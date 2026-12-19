# Development release review

**Public launch is blocked.** No push, deployment, public mining service, real-value issuance or release signing took place. All Git hashes are local. The historical Finux repository was left alone.

## ASERT issue A-01

The original implementation failed five additional checks. This source archive applies the review/asert fix and runs limits.rs by default. QDEV still uses fixed difficulty. The bundled Git history preserves the original revisions.

| Revision | Purpose |
|---|---|
| 989f145da1063bf700c3467259a6e067988d5fd6 | Owner's unmodified six files |
| 37100d56104260f11e9c1698c792a9a1f52d33af | Reproduction with failing edge cases |
| 299597400623457a04f7d5d9203e414be47f1600 | Arithmetic fix applied in this archive |

* Derived Ord compares little-endian limbs starting at the least significant one. It ranks 2^64 below 2^64−1. It can clamp a target of one to 2^64. The proposal compares from the high limb.
* Doubling 2^255 via a right-shifted 320-bit product truncates the 257th bit. It returns one instead of the maximum target. The proposal checks the high limb before dropping it.
* Narrowing either extreme shift to u32 before checking bounds can wrap by 2^32. Check the signed range first. Signed Euclidean floor is retained, including the negative one-second boundary.

The default suite exercises unchanged owner vectors. Run the regression suite with

```bash
cargo test --locked -p qoin-primitives --features audit-asert --test limits
```

The historical patch is already applied. scripts/release-gate.sh still blocks public release pending independent review and other gates.

## Other open gates

* The first real transfer ran on two separate loopback processes on the same machine. QDEV remains fixed difficulty. Private QTST uses bounded ASERT as described in QTST.md. No public-network genesis transaction, authenticated remote transport, autonomous relay, public QTST or QOIN activation, independent host test or explorer hosting is included.
* The Rust workspace has all 11 owner members. The desktop is a shared optional binary with three tabs plus individual CLI programs. Headless UI tests do not verify the actual Xubuntu graphics driver, speakers, sensors, recovery UX or 4 GB load. No automatic thermal protection without readable sensors. A local status request may block the UI. Network hash-rate estimates on this accelerated, second-resolution network would be misleading and are omitted. Wallet history is available by inspecting individual blocks. No indexed history, multi-input selection, address checksum, QR support or global name resolution.
* No FIPS validation claim. The Rust 1.82 primitives were tested separately. Crypto dependencies need 1.85. See https://rustsec.org/advisories/RUSTSEC-2026-0682.html for the reason for fips204 0.5.1. Offline lockfile comparison used the RustSec advisory-db snapshot and scripts/check-advisories.py. Two informational notices for unmaintained paste and ttf-parser require dependency review. This limited scan excludes native code and is not an independent audit.
* RandomX is vendored from an upstream tag. The binding matched upstream V2 reference hashes in both light and full mode. External miner protocol interoperability and independent source authentication remain open. Mutation tests are bounded, with no prolonged coverage-guided fuzzing. No independent cryptography assessment, audited key recovery, cold signing device, signed production distribution or independent reproducibility certification. No public node on Windows or Android. No private transfers, Graysend, legacy vault migration, content DAG service or external account requirement.
* Repeated configuration-specific builds and a local pristine target comparison are included as diagnostics. Build profiles with and without the desktop feature can resolve different transitive features. Compare like-for-like binaries. Supplied hashes check file integrity only. They do not establish publisher identity.
