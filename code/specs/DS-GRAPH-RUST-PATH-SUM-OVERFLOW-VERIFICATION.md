# Rust Graph Path-Sum Overflow Verification

## Source and scope

The reviewed 17-file delta is restacked as `0787a28f972623d75bf540ec225384e625aa8653` on exact live main `56ca5cb462cc0b6088956e8dd073dc5eb340ac0d`, on branch `codex/rust-path-sum-overflow-wasm-current-main`. It came from checked-overflow commit `cb465a03ac27f1df4703345ce00dda6ebe4fbc2d`, whose parent is `2bc27e7b885d0490a486f3b2700b9f3ddfaa8de9`. The scoped `2bc27e7b..56ca5cb4` path diff is empty; `56ca5cb4..0787a28f` contains exactly the reviewed 17 paths. Live main later advanced to `b6c0ece33df37e94ac28bb236f43f77a732148b9` (parent `56ca5cb462cc0b6088956e8dd073dc5eb340ac0d`); that commit has no paths in the Rust graph, WASM graph, related DT00 specs, overflow receipt, or data-structures backlog. The filtered core originally came from checked-overflow commit `ef687bc94c8059d3baaa26d87cddaf94d7e04104`, and the public Node consumer came from `47afcaf27183603cdc48465607ea4ebf2ddd908c`; unrelated lazy-iterator code and tests were excluded. The relevant graph verification is tracked in the data-structures backlog; no separate matching entry was found in `VER-BACKLOG.md`.

The established `try_shortest_path` API retains its exact `Result<Vec<String>, InvalidPathWeight>` signature and historical behavior: invalid weights are errors, while disconnected and connected-overflow cases return `Ok([])`. The additive `try_shortest_path_with_overflow` reports `DistanceOverflow { start, end }` only when endpoints are connected but no finite route sum remains. Same-node queries still return their one-node path, and the compatibility `shortest_path` API keeps its empty-vector error fallback. A finite alternate route wins even when another route overflows. Invalid-weight behavior is unchanged.

## Rust validation

The graph workspace `BUILD` command passed from `code/packages/rust` using its tracked workspace `Cargo.lock`: `cargo test --locked -p graph -- --nocapture` ran 27 tests across graph unit tests, the seven new overflow tests (including a compile-time typed legacy API compatibility assertion), existing fuzz/property/SAT tests, and weight preconditions. `cargo fmt -p graph -- --check` and `cargo clippy --locked -p graph --all-targets -- -D warnings` passed on Rust 1.101.0. The tracked workspace lock was used; no generated graph-local lockfile is included.

The independent route oracle enumerates simple routes from its own four-node edge list and tracks connectivity separately from finite accumulated costs. It covers all 729 assignments of absent, weight `1`, or `f64::MAX` to the six possible undirected edges, all 16 ordered endpoint pairs, and both graph representations: 23,328 bounded query/representation cases. Additional tests cover an overflowing connected route versus disconnection, a finite alternate route, exact binary64 behavior around the overflow midpoint, public error matching, and negative-control classifications. This is bounded evidence, not a proof over all graphs or floating-point values. No SAT/SMT proof was attempted.

## WASM consumer

The exact WASM package `BUILD` passed five unit tests. The task-owned artifact build ran `wasm-pack build --target nodejs --release --no-opt --out-dir pkg --locked`, then `node consumer.mjs` under Node `v24.22.3`. The consumer passed both adjacency-list and adjacency-matrix representations: additive `tryShortestPath` throws for invalid weights and returns an empty array on overflow; additive `tryShortestPathWithOverflow` distinguishes connected overflow from true disconnection; legacy fallback and finite alternate routes remain covered. Artifact hashes:

| Artifact | SHA-256 |
|---|---|
| `graph_wasm_bg.wasm` | `ade5f127dc0a98310b36c043d0f5c49e8622530022bb5e38034faa0acc3e8919` |
| `graph_wasm.js` | `e1834ce747ca3277a881fd231a6645e3fd1000fbdff56dad3cf1bd06b3ff2fb5` |
| `graph_wasm.d.ts` | `8fbff0b06963a5d850bb252bfd0b9a48c7e054b16812a237a691af06b0c03c48` |

## Toolchain provenance

Rust was absent initially. An isolated task-owned toolchain was installed from official sources under `/dev/shm`: stable channel date `2026-12-24`, rustc `1.101.0 (4fe83d837 2026-12-22)`, cargo `1.101.0`, rustfmt `1.12.0`, clippy `0.1.101`, and `wasm32-unknown-unknown`. Official wasm-pack release `v0.15.2` was downloaded from GitHub; its archive SHA-256 `2de6f571dc0dcaa5e141930310b2ac63be16d93712f74897c110399a16203adf` matched the release API digest. wasm-pack installed wasm-bindgen-cli `0.2.130` for the actual artifact build. The rustup-init download SHA-256 was `dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13`. Cargo target, registry, rustup, wasm-pack cache, and temporary files stayed in task-owned `/dev/shm` locations.

Independent review passed for the exact current-main restack. No new PR was opened under the current publication hold.
