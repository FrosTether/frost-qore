`p3-util` 0.8.0 from crates.io (Plonky3, MIT or Apache-2.0), with one line changed.

`apply_to_chunks` in `src/lib.rs` used `assume_init_ref` on a slice, which Rust 1.88 doesn't have yet. The same slice is now made with `slice::from_raw_parts`. Remove this copy, and the `[patch.crates-io]` line in the root `Cargo.toml`, once the repository builds with a Rust version that has it.

Only `apps/frozen-opus` uses it.
