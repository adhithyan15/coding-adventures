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
  - a regular (not symlinked) `Cargo.toml` with a `[package]` table;
  - at least one of the BUILD files the build tool runs: `BUILD`,
    `BUILD_linux`, `BUILD_mac`, `BUILD_mac_and_linux`, `BUILD_windows`.
    Other names (`BUILD_disabled`, `BUILD.bak`) never run, so they never
    count.

  Directories are skipped by the build tool's own list (`target`,
  `node_modules`, `vendor`, …), so the two agree on what is a package.
- **R2.** A crate *has tests* if either:
  - `tests/` holds a `.rs` file; or
  - a `.rs` file under `src/` carries a test attribute: `#[test]`, a path
    ending in `::test` such as `#[tokio::test]`, or a macro that generates
    the test function: `#[rstest]`, `#[test_case(…)]`,
    `#[wasm_bindgen_test]`.
- **R3.** A crate with tests must have at least one such BUILD file that
  *runs this crate's tests*:
  - **Starlark.** The build tool decides by the first non-blank,
    non-comment line (`IsStarlarkBuild`). A Starlark BUILD counts when it
    calls `rust_library(` or `rust_binary(`, which generate
    `cargo test -p <name>`. It is never also read as shell.
  - **Shell.** The file is split into statements. Lines joined by
    `\`-newline are one line; `;`, `&`, `&&`, `||` and `|` end a
    statement; `#` starts a comment. Each statement is judged on its own:
    - after leading `NAME=value` assignments and shell keywords (`if`,
      `then`, `exec`, …), the command must be `cargo test`,
      `cargo nextest run`, `cargo llvm-cov` (not `report`, `clean`,
      `show-env` or `run`), `cargo tarpaulin` or `wasm-pack test`;
    - `--no-run` and `--doc` do not count: they compile, or run doc tests
      only;
    - `--manifest-path` must name the crate's own `Cargo.toml` or a
      manifest in a directory containing the crate (its workspace root);
    - `--workspace --exclude <this crate>` does not count;
    - only cargo's own arguments are read: everything after `--` goes to
      the test binary.
  - **Scripts.** A statement that runs a shell script in the crate
    (`sh tools/x.sh`, `bash ./x.sh`, `./x.sh`) counts if the script's
    statements meet the rules above. Scripts are followed one level deep.
    `echo tools/x.sh` runs nothing and is not followed.
- **R4.** A test command whose `-p`/`--package` values name only other
  packages does not count. A value the gate cannot read as a package name
  (`-p "$PKG"`) is treated as another package.
- **R5.** Repository content is untrusted in a pull request:
  - symlinked files and directories are never followed;
  - a file over 32 MiB is an error, not a skip;
  - a file that cannot be read or decoded is an error (exit 2), not a
    finding.

## 3. The ratchet

Findings are keyed by the crate's repo-relative directory. The allowlist
is `code/specs/data/rust-build-tests/allowlist.json`. It follows CI-S15:

- a finding that is not listed fails (new untested crates are rejected);
- a listed crate that is no longer a finding fails (a fixed entry must be
  deleted in the same change, so it cannot quietly regress);
- every entry has a `reason` and a `reference` (an issue number);
- with `--base-ref`, the allowlist may not gain entries relative to that
  ref. Only a base tree that provably lacks the allowlist (an empty
  `git ls-tree`) switches this check off. Any git failure is an error,
  so a blobless CI checkout whose lazy fetch fails cannot skip it.

## 4. What this does not check

- That the tests *pass*, or that every target is built with every
  feature. The build tool and CI do that once the command runs.
- `#[cfg(test)]` modules without a test attribute, doc tests, or
  benches.
- Shell control flow. A test command behind an `if` that never fires, or
  inside a function that is never called, still counts. Scripts more than
  one level deep are not followed.
- Test-name filters. `cargo test some_filter` counts, even if the filter
  matches no test.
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

A security review found bypasses in the first version; each now has a
test. Twenty-three mutants of the script are each killed: the first nine
from phase 1, and fourteen after the review:
- statement splitting removed;
- `--no-run` accepted;
- arguments after `--` read as cargo's;
- a failed `git show` or `git ls-tree` read as "absent";
- symlinks followed;
- any `BUILD*` name accepted;
- any manifest accepted;
- `cargo` accepted anywhere in a statement;
- `nextest list` accepted;
- `--exclude` ignored;
- `"schema": true` accepted;
- no size cap;
- any Starlark file accepted.

When phase 1 landed, the repository had nine findings:
- `mosaic-compile`, fixed in the same change;
- `gc-core-capi`, which runs only `cargo check`;
- `wasm/mini-sqlite`, whose tests need a wasm host no BUILD provides;
- six `dart/*-native` FFI crates whose scripts build the Rust library but
  never run its `#[test]`s.

The last eight are allow-listed against #22330. A prototype also flagged
`macsyma-runtime` because it read only the first `-p`. R3's "among them"
fixes that, and a test pins it.
