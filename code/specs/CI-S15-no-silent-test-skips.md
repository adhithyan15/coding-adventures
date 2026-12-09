# CI-S15: Tests must not silently pass when they did not test anything

## Status

Phase 1 (detectors D1-D4, exact allowlist ratchet) is implemented in
`code/scripts/silent_skip_policy.py`, seeded from the tree it was written
against, and wired into the "Repo-wide metadata contracts" job. Phases 2-4 are
specified here and **not implemented**; the "Coverage and honest gaps" section
lists what the gate cannot see today. A check that does not exist is not a
passing check.

## Why: four incidents

A test that cannot fail reads as coverage. Each of these was green in CI.

1. **GE-225 smoke tests (#4915).** `lang-aot/tests/end_to_end_smoke.rs` called
   `is_ge225_lowering_gap(&msg)`, which accepted any error mentioning
   `UnsupportedOp`, `InvalidOperand`, `OutOfRegisters`, ... and then printed
   "skipping" and `return`ed. When the unified BASIC frontend began emitting
   `const_f64`, `lang-aot --emit=ge225` on `10 LET A = 5` broke
   (`const_* srcs[0] must be Int or Bool`) and stayed broken for months: the
   error text was in the "expected gap" category. Even the Brainfuck test, which
   can never succeed, reported a pass. PR #21092 fixes this instance.
2. **`sir-conformance` never ran.** The cross-backend conformance harness has no
   BUILD file (`PENDING` in `code/BUILD-EXEMPTIONS`), so CI never compiled its
   tests. Run by hand, its backends map `UnsupportedFeature` to
   `RunOutcome::Skipped` and 13 consumer arms swallow `Skipped(_) => {}`; nine
   cells skip and one `local_shadows_function` cell fails.
3. **`twig-dap` end-to-end tests always skip.** They `return` when the
   `twig-vm` binary is absent, and the crate's BUILD runs only
   `cargo test -p twig-dap`, which does not build `twig-vm`. The test that
   exists to catch DAP/VM regressions has not exercised them in CI. A second
   branch prints "breakpoint not hit; skipping value check", so a debugger
   regression looks identical to the optimised-away case.
4. **CLR matrix cells skip without `ilasm`.** `lang_matrix` cells for the CLR
   column quietly do nothing on a host without the assembler. This one has a
   working model of the fix (below): `cell_failed()` separates "no toolchain"
   from "the toolchain was here and the code is wrong", and
   `proven_columns_do_not_silently_skip` asserts that when a toolchain *is*
   present, every cell tagged for it ran.

An audit of `origin/main` found 31 high-risk sites (an error from the code under
test becomes a skip), about 1185 medium (a tool or artifact is missing) and about
901 low (platform: symlinks, root, Windows). The medium and low classes are
mostly legitimate; the high class never is.

## Rules

* **R1. A test must not turn an error produced by the code under test into a
  pass, a skip, or a `Skipped`/`None` outcome.** If compiling the program, running
  the backend, or parsing the input returns an error, the test either asserts that
  exact error (R2) or fails. Classifying errors by *category* ("any
  `InvalidOperand`") is the same mistake with a longer name: it turns every future
  bug in the category into a known gap.
* **R2. Known gaps and bugs are expected-failure tables.** A row names the case,
  its input and the exact error fragment (or the exact wrong output) the test
  expects. The test asserts the row *fails in that way*, and **fails when the gap
  closes**, forcing the row's removal. The model is `EXPECTED_GE225_UNSUPPORTED` in
  #21092. A `known_bug: Some(reason)` field that switches the assertion off is the
  anti-pattern: the reason is documentation, not an assertion.
* **R3. A skip for a missing tool is allowed only with a reason, and a CI lane
  that is supposed to have the tool must assert that it did not skip.** The model
  is `lang_matrix`'s `cell_failed()` plus `proven_columns_do_not_silently_skip`
  (a floor: tool present implies every tagged cell ran). Phase 2.
* **R4. Every ignore/skip marker carries a reason string.** Bare `#[ignore]`,
  `@pytest.mark.skip` with no `reason=`, an empty `t.Skip()` and the like are
  rejected. A committed `.skip(`, `xit(`, `it.only(`, or an unconditional
  `t.Skip()` as a test's first statement disables the test for everyone and is
  rejected outright (it may be listed with a reason and an owner, and then only
  shrinks).

## The gate (phase 1)

`python3 code/scripts/silent_skip_policy.py check [--base-ref REF]` scans every
tracked source file with four lexical detectors.

| Detector | Shape | Languages today |
|---|---|---|
| D1 | A test prints "skip..." (or is the body of a match arm / branch) and returns, on an error path: the print sits near `Err(..)`, `is_err()`, `*_gap(`, `known_bug`, or its message blames the code under test (`refused`, `unsupported`, `failed`, `lowering gap`, `not hit`, ...). Also the definition of an `is_*_gap` / `is_*_unsupported` error-text classifier taking a message. In Python, a skip inside an `except` handler; in Go, `if err != nil { t.Skip(...) }` with a code-blaming message. | Rust, Python, Go |
| D2 | An error is *mapped* to a `Skipped`/`Skip` value that consumers count: `Err(e) .. => Skipped(format!(.. e.message))`. | Rust |
| D3 | `known_bug: Some(reason)` data entries that turn an assertion off. | Rust |
| D4 | Unreasoned disable markers: bare or empty-reason `#[ignore]`; `@pytest.mark.skip`/`skipif`/`unittest.skip*`/`pytest.skip()`/`skipTest()` with no reason; committed `.skip(`/`.only(`/`xit`/`xdescribe`/`xtest` in JS/TS; `t.Skip()` as the first statement of a Go test. | Rust, Python, Go, TS/JS |

**Exclusions.** Messages about the *host* are not findings: platform keywords
(`windows`, `symlink`, `root`, `filesystem`, `privilege`, `unix`, `fifo`,
`mode-000`, `on this host`, ...) and missing-tool wording (`not on PATH`,
`unavailable`, `not installed`, `binary not present`, `no linker`, ...). Python
handlers for `ImportError`/`ModuleNotFoundError`/`FileNotFoundError`/`OSError`
(the optional-dependency and host-feature idiom) are not D1. A skip that is
guarded by `if err != nil` but says only `t.Skip(err)` is not flagged: the
scanner cannot tell a setup failure from a product failure, and says so rather
than guessing.

**Key and allowlist.** Each finding has the key

```
<repo-relative path>::<enclosing fn or case name>::<detector>::<sha1[:12] of the whitespace-normalised statement>[#n]
```

with no line number, so edits elsewhere in the file do not churn it, and `#n`
disambiguating identical statements in one function. The allowlist is
`code/specs/data/silent-skips/allowlist.json`: `schema`, `category_caps`, and
`entries` of `{key, category, reason, reference}`.

* Categories: `intrinsic-platform`, `missing-tool-with-floor`,
  `tracked-follow-up`. `reference` is an issue or PR (`#N`, `PR #N`) or the
  literal `unfiled`, which keeps untracked debt visible.
* A finding whose key is not listed **fails** (new silent skips are rejected).
* A listed key that is no longer found **fails** (stale: delete it in the change
  that fixes the site, so the fix cannot be quietly undone). This is the same
  "additions and stale entries are both rejected" rule as B06
  (`third_party_dependency_policy.py`).
* Per-category counts may not exceed `category_caps`, and with `--base-ref` the
  allowlist is compared with the one at that ref: any new entry or raised cap
  fails. Growth requires reviewers to see a change to the rule, not just to the
  list. Entries have a reason of at least 20 characters.

Seed state: 112 entries, all `tracked-follow-up`, 105 `unfiled` and 7 pointing at
#21092 (the GE-225 sites), as D1 27 / D2 3 / D3 74 / D4 8. `intrinsic-platform`
and `missing-tool-with-floor` start at cap 0.

**Interaction with #21092.** That PR deletes `is_ge225_lowering_gap` and its
call sites. The seven `PR #21092` entries then become stale, so whichever of the
two lands second must delete them from the allowlist (the stale check enforces
this).

## Phases

| Phase | Deliverable | Status |
|---|---|---|
| 1 | D1-D4 detectors, exact allowlist, base-ref growth check, tests with negative controls (including the GE-225 shape), CI wiring. | Implemented |
| 2 | D5: missing-tool skips as a per-file count ratchet (count may only fall), and R3 floors: CI lanes that provision a tool assert the tool's tests ran (`twig-vm` for `twig-dap`, `ilasm` for the CLR column, `node`, `zstd`, `git`). Category `missing-tool-with-floor` begins to be used, each entry naming the asserting floor test. | Not implemented |
| 3 | Make BUILD-less test code visible: a package whose tests exist but are `PENDING` in `code/BUILD-EXEMPTIONS` is reported with its skip/failure count (the `sir-conformance` incident). Sweep the 105 `unfiled` entries into issues and burn them down; convert `known_bug` corpora to R2 tables. | Not implemented |
| 4 | Other languages (Ruby, Java, Kotlin, Swift, Dart, Lua, Perl, Haskell, Elixir, C#), and a runtime check that parses test-runner output (`ignored`, `skipped`, `pending` totals) and compares with the committed expectation. | Not implemented |

## Coverage and honest gaps

* The scanner is lexical. It finds the shapes above; it does not follow data
  flow, so an error stored in a variable, returned as `None` by `.ok()`, or mapped
  to a skip in a helper whose name does not match `is_*_gap` is invisible.
  `Option`/`None` mappings are only caught where a print or a `Skipped` value is
  involved.
* Consumers that swallow `Skipped(_) => {}` silently (the 13 `sir-conformance`
  arms) are not flagged themselves; the *producer* mapping (D2) is. A consumer
  that counts `Skipped` as success with no floor is a phase 2 concern.
* Missing-tool skips are not findings in phase 1. Roughly 1185 of them exist;
  the `twig-dap` and CLR cases above are **not caught by phase 1** except for the
  "breakpoint not hit" branch. They are caught only when D5 and floors land.
* Platform skips are excluded by keyword, so a real bug phrased with a platform
  word (for example, "failed on this host") will not be flagged.
* Languages other than Rust, Python, Go and TS/JS are not scanned.
* Allowlist `reference` of `unfiled` means no tracker issue exists yet; the
  count is printed by `check` so it cannot be forgotten.
* The key hashes the statement text. Editing a skip's message changes its key and
  forces a delete-and-readd, which the base-ref check rejects: that is intended,
  since reworded excuses should be reviewed.
