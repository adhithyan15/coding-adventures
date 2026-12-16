# brick-proofs

The proofs program of the brick kit (ING05, slice K3): `gen`, `check`, `conform`,
`conform --chip` and `index`, plus the worked brick `ripple-adder` (`width=4` real instance,
`width=2` twin).

## Commands

```
cargo run -- gen                 write receipts/<brick>.txt and brick-versions.lock
cargo run -- check               regenerate every receipt, fail on any byte of difference
cargo run -- conform [BRICK]     the conformance rows below, per brick   [--versions-base FILE]
cargo run -- conform --chip LOCK check a chip's lock against the registered bricks
cargo run -- index [--check]     (re)write or compare the generated mod.rs indexes
```

Exit codes: 0 pass, 1 finding, 2 refusal (malformed argument, lock, path or brick directory;
never a panic).

## conform: one distinct, named reason per row

`registration`, `module-name`, `params-accepted`, `model-imports-builder`, `manifest-edge`,
`model-files`, `spec-digest`, `contract-missing`, `contract-incomplete`, `contract-not-pending`,
`prove-failed`, `obligation-missing`, `registry-mismatch`, `control-missing`, `sabotage-accepted`,
`no-real-instance`, `no-twin`, `twin-not-enumerated`, `receipt-missing`, `receipt-stale`,
`lock-not-pinned`, `lock-transition`, `index-stale`. The K4 sweep, K4 named sabotage and K5 votes are
printed as `pending`, never as a pass. `--chip` reasons: `lock-malformed`, `not-registered`,
`module-missing`, `module-changed`, `receipt-unavailable`, `claim-not-current`, `declared-mismatch`,
`brick-not-validated`.

The five planted defects (model imports the builder, control missing, contract missing, lock not
pinned, required obligation missing) are tests in `tests/test_conform.rs`; each asserts its own
reason, and nothing else fires.

## Adding a brick

Add `src/bricks/<name>.rs` (a `BrickProof`) and `brick-models/src/models/<name>.rs`, then run
`cargo run -- index`. The two `mod.rs` indexes are generated, sorted, and marked `merge=union`
in `.gitattributes`, so two branches adding different bricks merge without a conflict
(`tests/test_merge.rs` runs a real git merge). A build script was rejected: the capability
analyzer fails closed on `include!` and `#[path]`.

## Quality gates

fmt, clippy `-D warnings`, `cargo test`, `index --check`, `check`, `conform`, and the capability
analyzer. Evidence labels: tested, exhaustive, checked.
