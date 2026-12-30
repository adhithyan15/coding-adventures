# Changelog: `brick-proofs`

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

## 0.1.2 (K4: the sweep harness)

- **Row 5c, the single-cell sweep, replaces `pending (K4)`.** `conform` calls the brick's own `prove`
  with an engine that sweeps (`hw_proof::sweep`): every catalogue edit of every registered parameter
  set (the real instance by SAT miter, the twins also by enumeration) must be killed or be equivalent
  under the claims' `Env` and `Inv` with a DRAT certificate. Reasons `sweep-survivor` and
  `sweep-not-run` (no engine call, claims on a netlist that is not `build(params)`, a parameter set
  with no claim, a claim that fails on the unmutated netlist). `conform::sweep_outcome` is public.
- The named design sabotage stays `pending` as row 5d; K5 and the repository gates are unchanged.
- Measured: the whole `conform` run is about 3 s in a release build and 30 s in a debug build (the
  real 640 x 480 `vga-timing` sweep is 524 mutants by SAT). No receipt or lock byte changes.

## 0.1.3 (K4 round 2: what the sweep gate is made of)

- **Row 5c runs every claim on every mutant**: the reset, invariant and bmc claims as well as the
  miters, so a reset fault is killed by the reset claim instead of being called equivalent under a
  step claim whose `Env` excludes reset.
- **Constrained equivalents no longer inflate the score.** A mutant equivalent only under the claims'
  own `Env`/`Inv` stays in the denominator, and fails the row as `sweep-constrained-equivalent` unless
  the brick answers the new **required** `BrickProof::constrained_equivalents(params)` hook with a
  reason (no default, like `time_dependent`; empty is none). `ripple-adder` and `vga-timing` answer
  `None` and have none.
- **A twin must be enumerated in full** (`sweep-not-enumerated`); notes print `killed of total` and the
  `enumeration cross-check` line. `conform::sweep_outcome` takes the justification.
- Measured: whole `conform` about 3 s release; every sweep unchanged (all killed; one equivalent
  everywhere in the third `vga-timing` twin). No receipt or lock byte changes.

## 0.1.4 (K4 round 3)

- **`BrickProof::constrained_equivalents` now returns `Option<(usize, String)>`**: the expected number of
  mutants equivalent only under `Env`/`Inv`, and the reason. Row 5c fails (`sweep-constrained-equivalent`)
  when the observed count differs, when the reason is empty, or when a statement is made and the observed
  count is 0 (a stale waiver). `conform::sweep_outcome` takes `Option<(usize, &str)>`.
- `sweep-not-enumerated` names comb/step pairs and the mutants run (a budget-truncated sweep is not
  fully enumerated).
- Contracts `ripple-adder.md` and `vga-timing.md`: row 5c runs and gates the sweep; only the named design
  sabotage (5d) is pending. No receipt or lock byte changes.

## 0.1.5 (sweep enumeration of a sequential twin)

- **`gpio` registers `dir=1;width=2` as its twin; `dir=1;width=3` is now a second real set.** The
  width-3 twin (23 free bits) was past the sweep's 2^20 work cap, so row 5c failed it as
  `sweep-not-enumerated`; width 2 (17 bits) is enumerated on every mutant. Width 3 keeps its rows,
  byte for byte, including `exhaustive`. New sets at v1 need no version bump.
- With `hw-proof`'s netlist-only per-mutant enumeration, more sets fit the cap (the native check
  is done once, in the receipt's `exhaustive` row).

## Unreleased (B1a, #21576)

- **Retro-claims, combinational, instance form only**: new bricks `full-adder`, `incrementer`,
  `decrementer`, `subtractor`, `equal`, `is-zero`, `mux-tree`, `decoder`, and a third `ripple-adder`
  set, `width=8` (a second real instance).  Each has a contract, a receipt, `brick-versions.lock` rows
  (written by `gen`), `time_dependent() == false`, `constrained_equivalents == None`, and two model
  sabotages.  All pass `conform` including row 5c with no survivor and no constrained equivalent.
- `ripple-adder`'s receipt gains the `width=8` rows; its `width=2` and `width=4` rows and lock rows are
  unchanged.  No Ingot-4 receipt, `brick-cite` row or `bricks.lock` changes.
- Tests: `tests/test_comb_bricks.rs`; the registry-wide counts in `test_cli`, `test_chip`, `test_kit`,
  `test_independence` and `test_index` follow the ten registered bricks; `conform` is run among every
  registered brick (the lock pins them all); the planted-defect `Dummy` keeps the worked brick's first two
  sets (real `width=4`, twin `width=2`).

### B1a round 2

- **Collapsed miters fixed**: the `incrementer` and `decoder` models are reshaped (`a - (0 - cin)`, and a
  pair of unsigned comparisons per output); every `/miter` row of every brick says `collapsed no`
  (`tests/test_comb_bricks.rs::no_miter_row_collapses`).
- **Row 6 amended**: new required hook `BrickProof::no_size_parameter()` (no default).  A brick answering
  `true` registers exactly one real set that is itself enumerated with `domain full`, instead of a twin;
  otherwise `parameterless-shape` (new reason), `no-real-instance` or `exhaustive-not-full`.  `full-adder` is
  the first such brick: `variant=twin` and `full_adder_twin` are gone, its one set is `form=instance`.
- `equal` and `is-zero` twins are `width=5` (they take the builder's chunked path).
- Sabotage test pins a counterexample and `no such model sabotage`; contract wording says the model does
  not call or restate the builder; README and ING05 follow.

### B1a round 3

- Row 6's report line says when the size-less exception was taken (`6 no size parameter declared: one real
  set, enumerated`); a test pins that only `full-adder` declares `no_size_parameter()` over all bricks.
- Row 5c holds the one real set of a size-less brick to the twin's enumerated sweep
  (`conform::sweep_outcome_for`; `sweep_outcome` is unchanged for callers).
- Tests: an enumerated-but-restricted row of a size-less brick is `exhaustive-not-full`.  Contracts and
  READMEs describe the reshaped models and the independence caveat; ING05 wording fixed.

### B1a: declared collapsed-miter exception

- New required hook `BrickProof::collapsed_miter_reason(params)` (no default). Only `input-sync`
  declares one: it is wiring and registers, so every honest model hashes to the netlist's nodes.
- New conform row 6c and reason `miter-collapsed`: an undeclared or stale collapse fails, and a
  declaring brick needs, for every set, an `exhaustive` row (`domain full`, native cross-check) and a
  sweep enumerated in full with no survivor and no equivalent mutant. `conform::check_collapsed_miters`
  and `conform::SweepSummary` are public.
- `contracts/input-sync.md` says the functional evidence is the `exhaustive` row and the miter is
  `trivial-miter`. No receipt or lock byte changes.
- Tests: `no_miter_row_collapses` became `no_miter_row_of_a_combinational_brick_collapses`; new row 6c
  negative tests; the worked brick passes 12 rows; the per-catalogue-name note asks a wiring-only
  brick for `FlopSibling` (it has no gate to stick).

### B1a: collapsed-miter exception, review follow-ups

- Row 6c is now titled `6c no undeclared collapsed miter; a declared one is otherwise evidenced`.
- A declaring set must have no combinational cell (flops are allowed).
- The contract's `## Evidence` section must say `trivial-miter` exactly when some set declares a
  collapse (`conform::check_collapsed_label`).
- Every declaring set must reject every wiring sabotage (each flop `D` and output bit rewired or
  swapped; `conform::wiring_sabotages`, `conform::check_wiring_sabotages`). The sweep of a brick with
  no cell is flop and reset edits only and says nothing about wiring.
- Row 6b no longer counts a `/miter` row as SAT evidence unless it says `collapsed no`.
- Tests: the sweep test wants a score line for every catalogue name of each set's netlist; the
  no-collapse test covers every brick that declares none, not only combinational ones.

### B1a: collapsed-miter exception, review round 2

- Wiring sabotages now include each flop's reset and set pin (sources: the constants and input
  bits). Before, a cell-less netlist could have computed logic through an asynchronous reset pin
  wired to a data input without a rewiring being tried there.
- Only a functional (step or comb) claim's counterexample rejects a wiring sabotage; a `reset`
  claim's does not.
- A declaring set with no claim id or no module digest fails instead of being skipped or matched
  `None` to `None`.
- A declaring brick's Evidence section must carry the backticked `` `trivial-miter` ``; any mention
  still fails an undeclared one.
- Row 6b counts no row as SAT evidence unless it says `collapsed no`, whatever its id.
- `conform::wiring_sabotages` is an iterator; `conform::check_wiring_sabotages` returns the count or
  the reason; `conform::row6c_wiring` is public for tests.
