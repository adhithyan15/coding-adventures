# Rust graph edge-enumeration parity verification

## Source and scope

This local item starts from durable Rust overflow/WASM branch
`codex/rust-path-sum-overflow-wasm-current-main` at
`e303d5d9ca216afb64ae5bebf9f211e519889e5a`. Its reviewed source commit is
`0787a28f972623d75bf540ec225384e625aa8653`; the metadata tip does not
change that source. At this verification pass, live `origin/main` was
`d68851d1bb74c9f9f7caa51a53f5d623c2ee5bf3`. The merge base is
`56ca5cb462cc0b6088956e8dd073dc5eb340ac0d`; main since that base has
no Rust graph, WASM graph, or DT00 path changes. It does change the shared
data-structures backlog, so release must recheck and reconcile that row.

The code change canonicalizes matrix enumeration's endpoint names before
appending the tuple. Matrix indices remain insertion ordered. The list path,
public signature, weight sorting, and endpoint tie-breakers remain unchanged.
The WASM `edgesJson()` wrapper calls the same Rust method, so its installed Node
consumer now checks this behavior directly.

## Exact-source gates

Rust `1.101.0` (`4fe83d837`, 2026-12-22), rustfmt `1.12.0`, and Clippy
`0.1.101` were installed under task-owned `/dev/shm`. Against the tracked
Rust workspace `Cargo.lock`, all of these passed:

- `cargo test --locked -p graph` (30 tests: existing unit, overflow, property,
  fuzz, SAT, and weight suites plus three new edge tests)
- `cargo clippy --locked -p graph --all-targets -- -D warnings`
- `cargo build --locked -p graph`
- `cargo fmt -p graph -- --check`
- An external `cargo run --offline` consumer with `graph` as a path dependency;
  it asserted public `edges()` results for both representations.
- `cargo test --locked` in the WASM graph package (five tests)
- `wasm-pack build --target nodejs --release --no-opt --out-dir pkg --locked`
  with checksum-verified `wasm-pack 0.15.2`, followed by `node consumer.mjs`
  against the generated package. Both representations passed, including
  `edgesJson()` endpoint order. The `wasm32-unknown-unknown` target and
  wasm-bindgen-cli `0.2.130` were task-local.

## Independent model and limits

The oracle starts from raw caller edge tuples, independently normalizes pair
names, applies last-write-wins for repeated additions, and sorts by finite
weight and endpoints. It never reads a graph representation to derive the
expected result. The bounded suite covers all `2^10` subsets of four-node
unordered pairs including self-loops, two weight schedules (one all tied at
zero), two node insertion orders, and both representations: 8,192 graph
comparisons. A fixed `0xED6E_2026_5EED` seed generates 1,024 longer histories
of 48 additions each; each history is checked in both representations. A
focused regression checks nonlexical insertion, a zero-weight edge, an equal
weight tie, and a self-loop. Repeated enumeration and `edge_weight` lookups
check that enumeration leaves graph state intact.

This is finite-domain and replayable testing, not a proof for all graph sizes
or floating-point values. The existing shortest-path SAT test passed as part
of the full suite, but it does not establish endpoint-enumeration correctness.
A SAT encoding adds little to this local normalization contract.
