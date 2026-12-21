# CI-S17 — A Rust crate's BUILD runs the crate's tests

Status: phase 1 (gate on new findings, ratchet on existing ones).
Issue: #22275. Related: CI-S15 (no silent test skips).

## 1. Why

A test that is never run reads as coverage, but it is not. CI-S15 caught
tests that turn a failure into a pass. This spec catches a simpler case:
tests that no build ever starts.

`code/packages/rust/mosaic-compile/BUILD` was the single line
`cargo build -p mosaic-compile`. The crate's 16 unit and 18 integration
tests ran in no BUILD and no workflow. They happened to pass when run by
hand. A regression would have landed unseen. The Mosaic VER audit found
it (UI92, #22275).

## 2. Rules

- **R1.** A Rust crate is a directory under `code/packages/` or
  `code/programs/` that has:
  - a `Cargo.toml` with a `[package]` table;
  - at least one `BUILD` or `BUILD_<platform>` file.
- **R2.** A crate *has tests* if either:
  - `tests/` holds a `.rs` file; or
  - a `.rs` file under `src/` carries a test attribute: `#[test]`, or a
    path ending in `::test` such as `#[tokio::test]`.
- **R3.** A crate with tests must have at least one BUILD file (any
  platform) that *runs this crate's tests*. A BUILD runs them when:
  - it loads the Starlark `rust_library.star` or `rust_binary.star` rule,
    which generate `cargo test -p <name>`; or
  - one of its lines runs `cargo test`, `cargo nextest`,
    `cargo llvm-cov`, `cargo tarpaulin` or `wasm-pack test`, and either
    names no `-p`/`--package`, or names this crate's `[package].name`
    among them; or
  - it runs a shell script in the crate (`sh tools/x.sh`,
    `bash ./x.sh`) whose lines meet the previous point. Scripts are
    followed one level deep.
- **R4.** A test command that names only other packages
  (`cargo test -p other`) does not count for this crate.

## 3. The ratchet

Findings are keyed by the crate's repo-relative directory. The allowlist
is `code/specs/data/rust-build-tests/allowlist.json`. It follows CI-S15:

- a finding that is not listed fails (new untested crates are rejected);
- a listed crate that is no longer a finding fails (a fixed entry must be
  deleted in the same change, so it cannot quietly regress);
- every entry has a `reason` and a `reference` (an issue number);
- with `--base-ref`, the allowlist may not gain entries relative to that
  ref.

## 4. What this does not check

- That the tests *pass*, or that every target is built with every
  feature. The build tool and CI do that once the command runs.
- `#[cfg(test)]` modules without a test attribute, doc tests, or
  benches.
- Shell logic. A test command behind an `if` that never fires still
  counts. Scripts more than one level deep are not followed.
- Crates outside `code/packages/` and `code/programs/`.
- Languages other than Rust. The same shape applies elsewhere and can
  reuse this script's ratchet.

## 5. Evidence

`code/scripts/tests/test_rust_build_test_policy.py` covers:

- each R3 form, positive and negative;
- the R4 wrong-package case;
- script following, including a script that only builds;
- the ratchet: unlisted, stale and grown entries;
- a negative control that restores the old `mosaic-compile` BUILD in a
  temporary tree and expects a finding.

Nine mutants of the script are each killed by these tests:
- R4 removed;
- no comment stripping;
- a loose attribute match;
- scripts followed outside the crate;
- no stale-entry check;
- no growth check;
- build output not skipped;
- any Starlark rule accepted;
- `cargo testify` accepted.

When phase 1 landed, the repository had nine findings:
- `mosaic-compile`, fixed in the same change;
- `gc-core-capi`, which runs only `cargo check`;
- `wasm/mini-sqlite`, whose tests need a wasm host no BUILD provides;
- six `dart/*-native` FFI crates whose scripts build the Rust library but
  never run its `#[test]`s.

The last eight are allow-listed against #22330. A prototype also flagged
`macsyma-runtime` because it read only the first `-p`. R3's "among them"
fixes that, and a test pins it.
