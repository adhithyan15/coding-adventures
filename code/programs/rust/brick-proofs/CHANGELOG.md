# Changelog: `brick-proofs`

## Unreleased (B5, #21581)

- Bricks `port-decoder` (real `addr_w=8`, twin `addr_w=3`) and `mmio-decoder` (real `addr_w=16`,
  twin `addr_w=4`), each with three claims (total and exact, disjoint, `hit == OR(sel)`),
  contracts, receipts and lock rows.
- After review: both decoder contracts state that `select` values are exactly `0..n-1`, one table
  record per select line.

## Unreleased (B-cbus, #23301)

- Brick `cbus4` (the `cbus4` protocol monitor: real `banks=4;data_w=4`, twin `banks=2;data_w=1`)
  with contract, receipt and lock rows.  Depends on the new crate `hnl-bricks-bus`.
- After review: the contract numbers the rules by bit, says the proof property over a slave's netlist
  is deferred to B11, and records the `wdata` check of `check_cbus4_slave`; the real set has 28 free
  input bits (`rst` included) and 6 state bits.
- After the security re-review: the contract says the shape checks follow a flip-flop's
  asynchronous reset and set pins (no receipt or lock row changes).

## Unreleased (B6 security review)

- `timer` refuses widths above 10 (hostile parameters updated); `clock-enable-div` wording:
  `step/exhaustive` is exhaustive over the invariant-restricted domain.

## Unreleased (B6, #21582)

- Bricks `timer` (real `cnt_w=8;pre_w=4`, twin `3;2`) and `clock-enable-div` (real `div_w=16`,
  twin `4`) with contracts, receipts and lock rows.  Both time-dependent: `conform` runs parts 2
  and 3 of the ING05 2.10 pattern.

## Unreleased (B9, #21584)

- Brick `reset-sync` (real `stages=3`, twin `stages=2`) with its contract, receipt, lock rows and
  the structural lint `check_reset_synchroniser`.
- Security review: the contract names `gate.reset.recovery-removal-met` (proposed) and marks every
  proposed id; `receipts/reset-sync.txt` regenerated (the `spec` digest and `claim-sha` move with
  the model file's doc comment; the module digests do not).

## Unreleased (B2, #21578)

- Bricks `rom-image` (real `addr_w=8;data_w=8`, checked on every address; twin `3x4`) and
  `read-reg` (real `width=8`, twin `3`), with contracts, receipts and `brick-versions.lock` rows.
- `contracts/rom-cut.md`: the single definition of the ROM cut contract (no rung).
- New dependency: `hnl-bricks-mem`.

## 0.1.0

- New program (ING05 K3, #21571): `conform`, `conform --chip`, `index`, `gen`, `check`.
- Worked brick `ripple-adder` (`width=4` real, `width=2` twin) with contract, receipt and lock.
- Independence checks (source scan, manifest edges, model file list), the generated indexes and
  their `merge=union` attribute, hostile-input tests for every reader.
- Five planted-defect tests, each with its own named reason.

## 0.1.1 (K3 review round)

Two independent reviews found that `conform` could pass a non-conforming brick.

- **Model files are bound to disk** (`model-files-mismatch`): each listed file must equal
  `brick-models/src/models/<name>` byte for byte; the builder file is scanned for a model
  (`model-in-brick`).
- **A sabotage is rejected only by a counterexample, for every parameter set**; any other error is
  `sabotage-not-run`.
- Minimum obligations from kind and role; an empty or smaller declaration is `obligation-missing`.
- Manifest scan: `package = "..."`, `path = "..."`, dotted and top-level forms, every dependency
  table, path dependencies followed transitively, every `hnl-bricks-*` directory is a builder.
- Source scan: `#[path]`, `include!`, `extern crate`, `mod x;`, glob or aliased `crate`/`super`
  imports are `model-imports-hidden`; byte and C string prefixes are lexed.
- `conform --versions-base-git <ref>` and a BUILD line for the bump rule (pending, with the reason,
  when git cannot say).
- Row 7: the twin is checked by `method enumerated` and `domain full`; a lock row for an unregistered
  brick is `lock-stale`. Row 1 registers every brick together. Row 3: an empty section fails.
- `io::list_files` refuses non-regular entries as documented; `io::list_dirs`; the symlink limit of
  `read_file` is documented.

## 0.1.2 (K3 fix round 2)

A re-review reached `validated` three ways; each is closed and has a test that fails without the fix.

- **`netlist-not-built`**: the claims, every receipt row and every sabotage job must be about the
  module `build(params)` returns (a digest computed by `conform`), and a sabotage claim id must
  name a registered parameter set.
- **`model-in-brick`, now an allow-list**: the builder file may not name `Spec`, `Pred`, `SpecIo`,
  `SpecOut`, `NativeIo`, `NativeOut`, `BvDomain`, nor use macros, `mod`, `extern`, `include*!`,
  `#[path]`; it must name `brick_models::models::<own>`, and `.with_native(` takes a call of an
  imported name.
- **`model-crate-layout`**: `brick-models/src/lib.rs` is an exact fixed text; no `[lib]`, `[[bin]]`,
  `build` or non-path dependency in its manifest; `src/` holds only `lib.rs`, `capabilities.rs`,
  `models/`; `capabilities.rs` is scanned; `models/mod.rs` is index-checked.
- Model files: `macro_rules`, `macro` and `$` are `model-imports-hidden`.
- Manifest walk: backslash, `"""` and `'''` are refused; a missing path-dependency manifest, an
  absolute path, a path outside the packages root and a nested `[workspace]` are errors;
  `workspace = true` resolves against the packages root; the queue is bounded (512 crates).
- `git`: output is capped while reading, the caller's `GIT_DIR` and friends are removed,
  `GIT_CONFIG_NOSYSTEM=1`, `core.fsmonitor=false`; HEAD equal to the base prints
  `pending: base equals head`.
- `--require-versions-base` (pending bump rule becomes `FAIL bump-rule-undecided`); not in BUILD.
- A section of only `-`, `TBD` or `TODO` lines is empty. Hidden-import lookahead is capped.
- `required_capabilities.json` mentions the `git` subprocess. Threat model added to ING05 and the README.

## 0.1.3 (K3 fix round 3)

- **`model-in-brick`, use-root allow-list**: every `use` and inline path of a brick file starts at
  `crate::kit`, `brick_kit`, `brick_models::models::<own>`, `hnl_*`, `hw_proof`, `std`, `core` or
  `alloc` (a model in a sibling module is refused); no glob, no `move`; a name imported from the
  own model is not re-bound and a lower-case one is only called.
- **`model-crate-layout`**: `brick-proofs/src/` holds only the known modules; the `brick-models`
  manifest is read header by header and key by key (`[ lib ]`, `["lib"]`, `lib . path`, a top-level
  `lib = {...}`, `"build"`, `package.build` and the `auto*` keys are refused; only `package`,
  `dependencies`, `dev-dependencies`, `lints` are allowed); `build.rs` at the crate root; `src` and
  `models` must be real directories, not links (`io::list_all` returns a `Kind`).
- `kit::receipt` compares the brick's receipt with the text the engine returned (one call, byte for
  byte): a brick cannot write its own receipt.
- `git`: also removes `GIT_EXEC_PATH`, `GIT_COMMON_DIR`, `GIT_NAMESPACE`, `GIT_REPLACE_REF_BASE`,
  `GIT_GRAFT_FILE`, `GIT_CONFIG_COUNT`, `GIT_CONFIG_PARAMETERS`; sets `GIT_NO_REPLACE_OBJECTS` and
  `GIT_NO_LAZY_FETCH`; every run has a 30 s deadline (then `pending`). `git::run_command` is public.

## 0.1.4 (K3 fix round 4)

- **A model cannot come from another allowed crate**: no `hnl-*` crate reaches `hw-proof`; no file of
  `brick-kit` and no module of `brick-proofs` has `impl ... Spec/Pred for` or `Spec as ...` (token
  scan, `model-in-brick`).
- `with_env_parts` and `from_parts` are refused in a brick file; a row the minimum demands
  `exhaustive` for must be `method enumerated`, `domain full` on a real instance too
  (`exhaustive-not-full`).
- An inline table outside the dependencies in the `brick-models` manifest is refused.
- An unterminated `use` is reported once and the scan stops (no rescan). `git`: `saturating_add`,
  the kill on a failed reader join.
- Spec: known limits (cargo config files, process-group kill).
- The `brick-kit/src` scan also counts the directories it enters (at most 256), so a tree of empty
  directories, which adds no `.rs` file to count, cannot make the walk unbounded.
- The three scan-cost tests (`i6_unclosed_groups_…`, `r4_an_unterminated_use_…`) no longer assert
  `elapsed() < 3 s`. That bound failed on a macOS runner in a debug build at 3.002 s for the linear
  scan. Each now times the scan at n and 8n (best of 5) and requires a ratio under 32. Locally the
  linear scan measures 7–10× and a deliberately quadratic rescan 72×.

## Unreleased (B14, #21575)

- New brick `vga-timing` (contract, receipt, three parameter sets, five model sabotages), registered
  in `bricks::all()`; adds the `hnl-bricks-io` path dependency.
- `kit`: `Rung` (`tested`, `exhaustive`, `checked`; no `bounded`), `PatternPart` and the default
  trait method `pattern()`.  `conform`: row 6b reports each part of the pattern and the weakest
  rung (a part that fails is `pattern-failed`); part 1 is derived from the receipt rows.
- `conform`: the `spec` digest of a `kind reset` row binds the model source and the initial state.
- `conform --chip` judges each cited brick among all registered bricks (the committed lock pins all).
- Tests that assumed one brick (`test_chip`, `test_cli`, `test_conform`, `test_independence`,
  `test_index`) now expect two; new `tests/test_vga_timing.rs`.

### B14 round 2

- Third twin `8 x 5` (a power-of-two line, no back porch, front porches); sixth sabotage
  `out-of-range-no-wrap` (only the every-state claims are run for it; the step claim under the
  invariant accepts it, asserted in `tests/test_vga_timing.rs`).
- `BrickProof::time_dependent()`: row 6b is declared, never opt-in; a declared brick with no
  parts, or parts without the declaration, is `pattern-failed`.  Only parts 2 and 3 are accepted,
  part 2 at most `exhaustive`, part 3 at most `tested`.  Part 1 prints "from every state" only with
  the rows that earn it, else "under the invariant".
- Part 2 also reads the porches and the picture off the machine's waveform and enumerates every
  state of each registered set (the next `h` below `h_total`; the next `v` below `v_total` at a
  line end).  Part 3 says it starts from the all-ones state.
- A `kind reset` row that matches no registered set is a `spec-digest` failure.

### B14 coordinator follow-up (after the round-2 re-review)

- `BrickProof::time_dependent()` no longer has a default. Every brick (and every test double)
  now answers it explicitly, so a new time-dependent brick cannot skip row 6b by staying silent.
  `ripple-adder` declares `false`.
- The part-1 failure reason now says "checked by SAT", not "proved by SAT". The evidence ladder
  never says "proved".

## 0.1.3 (B4, #21580)

- Bricks `port-latch`, `input-sync`, `gpio` with contracts, receipts and lock rows.
- `kit::check_synchronised_input`: the structural lint of an asynchronous pin, run inside `prove`.
- Netlist sabotage tests and the `intel4004-simulator` `WRR`/`RDR`/`WMP` replay (dev-dependency).
