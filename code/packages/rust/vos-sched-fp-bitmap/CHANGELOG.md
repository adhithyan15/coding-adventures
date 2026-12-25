# Changelog

All notable changes to this package are documented here.

## Unreleased — fewer spurious Windows build refusals (#22888)

- The Windows build of this package should no longer be refused with "Windows
  Job had additional active processes when its root exited" because a finished
  control run left its `conhost.exe` still shutting down. Each D174 supervisor
  now waits up to five seconds for that console host, and refuses the build with
  its own message if it cannot identify the host or the host does not exit.
  What counts as a passing run is unchanged.

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now run the monkey-patch policy scoped
  to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## Unreleased — supervised bitmap BUILD evidence (VOS-D174)

- Existing Windows `LD_LIBRARY_PATH` refusals now report the first rejected
  entry through the same bounded, refusal-only diagnostic as `PATH`. The
  runner still refuses the path; this does not add a loader allowance. A
  bounded `sysroot_lib_candidate` boolean identifies only an exact safe
  `<sysroot>\lib` spelling on that refusal and grants no permission.
- The `ghost`-feature BUILD uses one positive Cargo harness artifact and a
  newly written manifest for its 17 direct negative controls. The Linux pilot
  passed; fresh native Windows CI remains pending. Refusal diagnostics now
  distinguish Windows member-image query outcomes and first cleanup-failure
  stages. Forced teardown releases a signalled root handle before the existing
  Job-zero accounting check, while retaining the Job, readers, deadline, and
  refusal rules. These diagnostics and ordering changes make no historical
  Windows failure-cause claim.

## Unreleased — the component check and the coverage gate (VOS-039a)
- Regenerate the source-bound Warrant evidence harness for the shared manifest writer contract: requested manifest write failures now produce exit status 1 after complete TAP output.

- `BUILD` and `BUILD_windows` are now **generated** by `vos-link gen-build` (VOS04 5.6) from `vos.toml`, `evidence.bindings`, the document and the new `warrant/sabotage.plan`, and `vos-link check-component` requires them byte for byte (a text lint over BUILD was bypassable by single-line tricks). `vos.toml` declares `coverage-floor = 95`, enforced by a Linux `cargo tarpaulin ... --fail-under 95` line (VOS-D070). Every sabotage line now runs through the shared checker `code/scripts/warrant_negctl.py` (VOS-D099, closing VOS-D088); no claim or fault lost its line (`sabotage.plan` is the old lines, one entry each). `warrant/sabotage.plan` gained `dispatch_safe` (wrong-ctor, field-zero): every claim that calls a bound operation must be attacked.  Measured line coverage of `src/lib.rs`: 100%.

## Heap rows restored (VOS-038c)

- `heap <= 0` is declared on every bound operation again (VOS-D063): the harness's heap observer now
  counts the export call only, not its own result marshalling. `warrant/impl.part`, the generated
  `code/specs/vos-sched-fp-bitmap.warrant`, `tests/generated/warrant_evidence.rs` and `evidence/test-manifest.json`
  regenerated; every operation records `max_observed_heap 0`.

## Unreleased — regenerated evidence harness (VOS-038b)

- `tests/generated/warrant_evidence.rs` regenerated with `gen_evidence` for the observer timeout clamp (`WARRANT_OBS_TIMEOUT_SECS` at most 24 h, `checked_add` deadline; VER04j). No test, case count or recorded evidence manifest changes.

## [0.1.0] - Unreleased

### Changed (VOS-038a, WX-SV2)

- `init` is bound with `field-flip` (never inert on the zero state) and `alpha_w` with
  `field-zero,field-flip`; the harness is regenerated. The three `init` controls now pass
  (`canon_init` catches a mask of 1), so `warrant/check_evidence.sh` is **deleted** and BUILD runs
  the suite plainly: 71 ok, exit 0. New sabotage lines: `canon_init`, `safety_init` (flip of `init`
  and of `alpha_w`), `canon_{insert,remove,dispatch}_post` (flip of `alpha_w`).

### Changed (VOS-D081)

- Regenerated for the contract's new `safety_init` claim: `code/specs/vos-sched-fp-bitmap.warrant`, the
  generated harness and the manifest. 13 exhaustive claims, 394,500 cases; `warrant/check_evidence.sh`
  now pins 64 ok (was 61) next to the same three known-inert `init` controls. A mask-8 `init` fails
  `canon_init` and `safety_init` (checked in a scratch copy). No sabotage line for `safety_init`: its
  only fault, `field-zero` on `alpha_w`, is inert on the empty state.

### Added

- VOS-011: the fixed-priority bitmap scheduler (`code/specs/VOS10-scheduler-contract.md`
  section 11.1). `impl Sched for FpBitmap` at `N = 8`: a one-byte ready set, `insert` and
  `remove` as a checked-shift set and clear, `dispatch` as the highest set bit found by a
  three-stage branch-free `clz8`, cleared. `no_std`, `forbid(unsafe_code)`, no loop, no
  division, no panic path, `clippy::arithmetic_side_effects` denied.
- The ghost face (VOS02 section 4): feature `ghost`, a public-field `Image`, `AbsW`, `CfgN`,
  and `vos_ghost_{init,insert_out,insert_img,remove_out,remove_img,dispatch_out,dispatch_img,alpha_w,cfg_n}`
  re-exported at the crate root.
- `vos.toml` (class K, kind `production`, contract `vos-sched-contract`, obligations
  canonical, policy and safety), `warrant/impl.part`, `required_capabilities.json` (empty).
- `code/specs/vos-sched-fp-bitmap.warrant`: the first document produced by `vos-link gen-doc`
  on a real implementation; `vos-link check-doc` is in BUILD.
- `tests/behaviour.rs`: every state and every id against a plain reference model, with and
  without the ghost face; 100% line coverage measured once by hand (not part of BUILD).

- The VER04h evidence: `evidence.bindings` (every operation bound to a `vos_ghost_` wrapper),
  `tests/generated/warrant_evidence.rs` and its shim, `evidence/test-manifest.json`, the
  regeneration check and sabotage lines in BUILD. 12 exhaustive claims, 394,498 cases, all
  at or below 65,536; the `init` / `field-zero` controls are known-inert (VOS-D065) and named
  in `warrant/check_evidence.sh`.
- `heap <= 0` rows only on `insert_out` and `remove_out` (VOS-D063).

### Changed

- WD-HARN1b: `tests/generated/warrant_evidence.rs` regenerated with `gen_evidence` for the WD-HARN1b
  changes to the obs region of the Warrant prelude (`Bail out!` is written with `writeln!` to
  stderr, the dead latch is gone). No hand edit; `evidence/` is unchanged and
  `warrant/check_evidence.sh` reports the same result as on main.
- The sabotage lines in `BUILD` and `BUILD_windows` now fail when the sabotaged run prints
  `Bail out!`, not only when it lacks a `not ok ` line (a hang after an intended failure no longer
  passes silently).
