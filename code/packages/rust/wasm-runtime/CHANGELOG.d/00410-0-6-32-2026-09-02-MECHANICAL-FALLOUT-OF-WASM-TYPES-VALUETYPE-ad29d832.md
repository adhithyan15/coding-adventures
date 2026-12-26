## [0.6.32] — 2026-09-02 (mechanical fallout of `wasm_types::ValueType::ArrayRefAny`, W38 slice 0)

`wasm-types` 0.1.26 added `ValueType::ArrayRefAny` (`code/specs/
W38-wasm-gc-array-bulk-ops.md` Correction 3, see that crate's own
CHANGELOG). This crate's `call()`'s own lossy-legacy-`i64`-round-trip
match (params-to-`WasmValue` conversion) joins the same "no vendored
corpus directive passes one as a top-level `invoke` argument" placeholder
group `Eqref`/`StructRefAny` (W37) already joined -- one new match arm,
kept exhaustive. No behavior change in this crate.

