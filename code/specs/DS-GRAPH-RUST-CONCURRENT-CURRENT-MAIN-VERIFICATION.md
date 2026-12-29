# Rust ConcurrentGraph current-main verification

## Source and contract

This local warehouse item is based on exact `origin/main`
`bbf68090edf07ea52df9b57d95dd47712d6d59c9`, whose Rust graph source is
`graph.rs@b31654106d559c1e7595d535fc90d7e0b1aefa6d`. Spec-first commit
`9fec07e4c1` defines the owner and
bounded history profile. Separate changelog migration
`8c58987d63` moved the legacy aggregate
byte-exactly into seven shard files: its original and rendered SHA-256 is
`5b3dd0d6c96f67123abed732c2a838ba1c9abccf11cb1078e990904f64d4b8a9`.
A new `00070` feature shard follows that migration. The existing sequential
`graph.rs`, algorithms, Cargo manifest, and WASM surface are unchanged.

`ConcurrentGraph` is a private `Arc<RwLock<Graph>>` owner. Its cloned handles
share state, while `snapshot()` deep-clones a detached `Graph` under one read
lock. Its node, edge, property, and enumeration primitives each take one lock
and return owned values. `Into<String>` conversion happens before the guard;
no public method runs caller closures under a guard. A poisoned lock returns
`ConcurrentGraphError::Poisoned`; ordinary graph errors map to
`ConcurrentGraphError::Graph` without changing `GraphError`.

## Package and consumer gates

Task-local Rust 1.101.0 ran `cargo test --locked -p graph`. The suite passed
12 library tests (including four new owner tests), two new independent history
tests, and the existing shortest-path fuzz, property, SAT, and weight tests.
`cargo clippy --locked -p graph --all-targets -- -D warnings` passed. A fresh
external path-dependent crate built and ran offline with a lockfile, compiled
a `Send + Sync` assertion, used a copied handle on another OS thread, read a
detached matrix snapshot with a zero-weight edge, and mapped a public error.
This establishes a local consumer check, not crate publication.

The model in `tests/concurrent_histories.rs` stores independent node and
canonical-edge maps, without asking `Graph` for expected results. Five fixed
seeds and all 256 byte-sized seeds per representation yielded 522 four-call
histories and 2,088 operations. Each uses distinct OS threads and an invocation
barrier. The checker enumerates at most 4! sequential orders compatible with
recorded results, final snapshot, and response-before-invocation precedence.
A separate two-thread staggered history has an actual precedence edge;
mutating its read outcome and an impossible single-read history are rejected.
Workers have bounded receive timeouts. These checks are bounded evidence,
not a general linearizability, race-freedom, fairness, starvation, or deadlock
proof. A fixed-size SAT encoding of the same at-most-24 orders is feasible,
but direct enumeration is simpler here; no concurrency SAT solver was run.
The pre-existing shortest-path SAT test passing does not prove concurrency.

## Repository integration and review

The global compiled `doc-shard-cli --check` passed after the feature shard.
`sync-boundary --check` and the 210-case conformance corpus passed with the
unchanged current-main boundary digest. Go 1.26.1 built the repository's one
active build tool; its `internal/cigates` tests passed. A disposable full
checkout at commit `088b0b403d703adc44c1e721aba287e71b167235`, tree
`e6a05997b3a5c4e71965414567254316e3c71b2a`, ran the normal-validation
`-emit-plan` with `-diff-base bbf68090edf07ea52df9b57d95dd47712d6d59c9`.
It discovered 6,535 packages, selected 2 changed and 998 affected (including
repository-wide input consumers and prerequisites), and passed orphan checks
with 29 pending repository exemptions. Neutral and optional Dart, Java, and
Kotlin build-tool conformance steps were all false. A second exact plan with
`-diff-base 8c58987d63` isolated the feature delta: 1 changed, 991 affected,
the same conformance flags false. These plans report selected local work; they
do not mean 998 or 991 package BUILD commands were run. The many affected
packages reflect repository-wide consumers of changed paths, not additional
build-tool port execution. The plans predate this receipt-only evidence update;
source and selector paths are unchanged.

Independent correctness and security review passed at staged tree
`b525d52ad41704530dba7986feb5a5a99b073f72`; remote upload and
verification remain pending.
The Windows BUILD script was inspected on Linux but not run on Windows. No
hosted CI, PR, or published package is claimed.
