# Rust graph edge endpoint parity — current-main verification

## Source and scope

This candidate starts directly from `origin/main@012c54a2c2412dd64c18f66b22d8f7bfa664118d`. The old reviewed source is `warehouse/codex-rust-edges-parity-6928ffc0@acc6e59806b1582d255a26a6dd3725c3d505b1cc`, based on `e303d5d9`. Only the matrix `Graph::edges()` endpoint normalization, focused test, DT00 contract, README paragraph, and a compatible WASM consumer check were reapplied. The old branch was not cherry-picked: current main's `graph.rs` has merged #20222 weight validation and its WASM graph does not expose all old overflow methods. The public method signatures, weight validation, edge sorting, list representation, and other graph algorithms are unchanged.

The selection/as-of main ref is `012c54a2`; candidate paths are a new change from that exact tree. Before delivery, recheck any main advance for overlap in Rust graph, WASM graph, this profile, and the shared backlog.

## Exact-source gates

On task-local Rust 1.101.0 (rustc `4fe83d837`), from the tracked Rust workspace and `Cargo.lock`:

- `cargo fmt -p graph -- --check`: passed.
- `cargo test --locked -p graph`: passed. All 23 tests passed: three new edge tests plus existing unit, replay fuzz, property, SAT, and weight suites.
- `cargo clippy --locked -p graph --all-targets -- -D warnings`: passed.
- `cargo build --locked -p graph`: passed.
- An external, separate Cargo binary with a path dependency on this exact graph source passed for both representations and reversed node insertion.
- `cargo test --locked` in `code/packages/wasm/graph`: four tests passed.
- `wasm-pack 0.15.2 build --target nodejs --release --no-opt --out-dir pkg --locked` passed with task-local `wasm32-unknown-unknown` and wasm-bindgen-cli `0.2.130`. Node `v24.22.3` ran the generated `consumer.mjs` successfully for both representations. The generated `pkg/graph_wasm.js` SHA-256 was `5307b629ba6fac9a9f06a39b037b06be093bc07955aedea22733955380a4e44b`; `pkg/graph_wasm_bg.wasm` was `644878e64289f85b174e7fa00b7819e8c61624b83f693a880e209f6aab4e607e`.

## Independent model and limits

The oracle starts from raw caller edge pairs, independently normalizes names, applies last-write-wins for repeated additions, and sorts by finite weight then endpoint. It does not read graph storage or call `Graph::edges()` to derive expected results. All `2^10` subsets of ten unordered four-node pairs (including loops), two weight schedules, two node insertion orders, and both representations give 8,192 graph comparisons. A fixed `0xED6E_2026_5EED` seed generates 1,024 histories of 48 additions; each is checked in both representations. Directed tests cover a reversed insertion order, a zero-weight edge, ties, and a self-loop. Repeated enumeration and `edge_weight` checks validate no mutation from listing.

These are bounded tests, not a proof for all graphs or IEEE-754 values. The existing shortest-path SAT test passed as part of the package suite but does not prove edge endpoint parity; a new SAT encoding would add little for this local normalization rule. No hosted CI, PR merge, publication, or public registry install is claimed. Independent correctness and CI-S19 security review passed for the staged source/test tree; the finishing commit trailer will pin the final reviewed tree after this receipt update.
