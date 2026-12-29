# Borrowing the VM during a reference scan

The caller keeps the constructor result alive and borrows its VM for all
windows of a single scan. Applying `?` to the owned result would extract the
VM. The local Clippy expectation documents that choice. A failed setup
returns the original error. Every call still admits and reserves its own
workspace before searching.

A freshly compiled pattern uses Reference under Auto. Preparing a bulk
plan and selecting a backend remain separate operations. The current
scalar bulk plan accepts a restricted whole-text literal shape. Choices
with Split or Switch instructions fall outside it. This change leaves
backend selection and bulk execution alone.

The next two sections are older than the last one, and they do not share
one source. The compiler observation comes from an earlier compilation:
VM `src` tree `4b91461833c586783f2010af2a0a3274aa9f266f` (commit
`52795106dd`) against baseline `010b85f6ebce970f46f7846d5b20a9f7f71abf66`
(commit `24cb9db81e`). The first set of checks describes the source
published at `1f4130335965b19a00bb5bf68a1d5b206f60c3d9`, whose VM `src`
tree is `89411f6be6b6c8147200449976e491267165bfa4`. Neither was rerun on
the later source, which the last section covers.

## Earlier compiler observation

With Rust 1.100.0 on x86-64, the VM `src` trees compared were
`010b85f6ebce970f46f7846d5b20a9f7f71abf66` and
`4b91461833c586783f2010af2a0a3274aa9f266f`. The first scan copied a
552-byte tail after successful construction. In the second, each search
used the constructor's destination directly. The scan's stack reservation
fell from 1,336 to 792 bytes. Cleanup gained result-tag checks. The four
initial vector reservations in simple reference queries remained.

This compilation preceded the window-map integration and local lint
expectation. Final code generation may differ. No query timings were
collected for this change and these observations establish no speedup.

## Checks after integration (earlier source)

The VM `src` tree was `89411f6be6b6c8147200449976e491267165bfa4`
after integrating main `2b3bf1bdb36293076a3d40f22691b62b893263a6`.

- The ownership comparison covered 56 whole-text cases per configuration,
  including success, captures, typed refusals, usage and executor reports.
  Trace builds also compared instruction traces. A visitor returned an
  error during Search and EachLine. Each stopped at the first visit and
  a fresh call found both matches. This tested visitor failure without
  forcing the allocator to fail.
- The VM passed 178 trace units, 214 trace integration and documentation
  cases, 177 non-trace units and 11 non-trace bounded fuzz cases. Counts
  include repetition across modes. The 14 ignored occurrences comprise five
  long campaigns per mode and four external PCRE2 or Z3 checks.
- Instrumented coverage passed 176 trace units. Both exhaustive ambiguity
  checks ran in the full suite only. Tests reached 6,610 of 7,101 unique
  count-bearing rows across 36 source files, including 628 of 686 in
  `checked.rs` and all four added rows with counts. This includes
  interleaved test hooks and excludes separate test files and final
  inline test modules. Branch coverage and safety remain unproven.
- Pomsky passed 57 cases and Rosie passed 48. Each frontend capability
  check passed with four dependencies unanalyzed under VER08a G-1,
  including the VM. The VM capability check failed with the same 32
  findings as main. No waiver or transitive certificate follows.
- Formatting, all-target trace Clippy, five shipping library checks,
  Cargo dependency inventory, CI-S17, VM-scoped monkey-patch policy,
  lessons and diff checks passed.

## Checks after integrating main `b674d4713b34`

Main `b674d4713b34257f629c733c04d2e6391260998f` was merged in commit
`17719587ea56bc6c6043d554feeea9bdbefdda57`, the source checked here
(tree `34924d1fe96c4dfcbe99e595beefada98904ec34`, VM `src` tree
`d544b2b63195f6b521c6f9eba1366a56704cbc41`). The lab-branch commit that first
added this section changed only this file. Main brought deferred scalar advancement and
streamed trie pricing into the same crate. The two conflicts, a test module
list and a SAFEX21 section, were additive. The borrow itself is unchanged.

The toolchain was rustc 1.100.0 (`0ef1bc386`, 2026-11-09) and cargo 1.100.0
on aarch64-apple-darwin, selected with `RUSTUP_TOOLCHAIN=1.100.0`. The
checkout was sparse. The compiler observation above was not repeated, and
no timings were collected. Nothing here establishes a speedup.

Each line of the three `BUILD` files ran from its crate directory, with
its `--config` flags, and all exited 0:

| `BUILD` command | passed | failed | ignored |
| --- | ---: | ---: | ---: |
| VM `cargo test --locked -p safex-vm --features trace` | 406 | 0 | 9 |
| VM `cargo test --locked -p safex-vm --lib` | 191 | 0 | 0 |
| VM `cargo test --locked -p safex-vm --test fuzz_targets` | 11 | 0 | 5 |
| Pomsky `cargo test --locked -p safex-pomsky` | 57 | 0 | 0 |
| Rosie `cargo test --locked -p safex-rosie` | 48 | 0 | 0 |

The 406 trace cases are 192 unit, 200 integration and 14 documentation
tests. The VM total is 608 passed and 14 ignored, counting repetition
across modes. No test was filtered out of these runs.

These also exited 0, run from `code/packages/rust` unless a script path is
shown:

- `cargo fmt -p safex-vm -- --check`
- `cargo clippy --locked -p safex-vm --all-targets -- -D warnings`, with
  and without `--features trace`
- `cargo check --locked -p <crate> --lib` for `safex-vm`, `safex-lang`,
  `safex-regex`, `safex-pomsky` and `safex-rosie`
- `python3.13 code/scripts/third_party_dependency_policy.py check
  --ecosystem cargo` (71 approved names, 1,899 manifests)
- `python3.13 code/scripts/monkey_patch_policy.py check --only
  code/packages/rust/safex-vm`
- `python3.13 code/scripts/lessons.py validate` and `git diff --check
  origin/main...HEAD`

`python3.13 code/scripts/rust_build_test_policy.py check` exited 1 in the
sparse checkout: seven allow-listed Dart and Wasm crates were not on disk.
With `--root` set to a `git archive` copy of the `code` tree at the merge
commit, it exited 0 with all seven still findings.

The Pomsky and Rosie capability checks in their `BUILD` files passed, each
with four dependencies unanalyzed under VER08a G-1, including the VM. The
VM check (`cargo run --locked -q -p
coding_adventures_ca_capability_analyzer -- --dir .`) exited 1 with 32
findings. A `git archive` copy of the VM crate at the same main commit gave
the same 32 after line and column numbers were removed. No waiver or
certificate follows.

Coverage used cargo-llvm-cov 0.9.0 on the trace unit tests only:
`cargo llvm-cov --locked -p safex-vm --features trace --lib -- --skip
checker_agrees_with_brute_force`. It passed 190 tests and filtered out the
two exhaustive checker tests, which ran in the full suite. Line coverage
was 680 of 727 in `checked.rs`, 958 of 976 in `vm.rs`, and 8,583 of 9,067
over 32 source files, leaving out files named `*tests.rs`. Inline test
modules and test hooks are included. These are LLVM's per-file line
summaries, not the unique-row count used above, so the two are not
comparable. The constructor call, both match arms (including the failed
setup return) and the following use of the VM had nonzero counts. Branch
coverage and safety remain unproven.

### Added refusal and comparison tests

Commit `3d6d9242ed5d1906fcfbf67cf0869e480fca57d0` (tree
`cbd6efea199fff284da4f16cba4890166da2a0e6`, VM `src` tree
`72006bfbeb7ee66c839d0d8892e5c5d1c3b62467`) changes only
`src/checked/setup_tests.rs`. The lab-branch commit that first added this
subsection changed only this file. The main commit and toolchain are those above.

A refused workspace admission under Search and EachLine never reaches the
visitor, and leaves usage empty. The same scan with exactly enough budget
visits three matches. The owned-versus-borrowed comparison now also covers
Search and EachLine, up to the first match. It does not compare iteration
past the first match, and no allocator failure was forced.

On this source the three VM `BUILD` commands exited 0: 407 passed and 9
ignored with `--features trace`, 192 passed in the `--lib` run, and 11
passed with 5 ignored in the fuzz targets. That is 610 passed and 14
ignored, with none failed or filtered out. `cargo fmt -p safex-vm --
--check` and all-target Clippy with `-D warnings`, with and without
`--features trace`, exited 0.

The frontend tests, library checks, policy scripts, capability analysis and
coverage were not rerun. Their results above belong to the merge commit.
