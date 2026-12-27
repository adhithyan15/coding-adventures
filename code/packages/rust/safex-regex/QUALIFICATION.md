# Standalone regex front-end qualification

Qualified on Linux x86_64 with Rust 1.100.0. The front-end implementation
changes are recorded in `1eec604f32154c581517825c1d5647e899d2150a`; the complete
BUILD, formatting and Clippy were repeated after merging the landed memo
change on main at `5c0c2c7d08b59cd2e1c2b8aa72159dbb84f814c1`.

## Completed

- The complete package `BUILD`, including its configured optimization, debug
  assertions and overflow checks, passes after the class-item fix.
- `cargo fmt -p safex-regex -- --check` and all-target Clippy with warnings
  denied pass.
- The repository dependency-policy check against `origin/main` passes: the
  inventory matches 70 approved names across 1,886 manifests at this base.
  The package adds no third-party runtime dependency or approved name;
  `regex` and the test bootstrap are development dependencies.
- Result conversion accounts for simultaneous retained core capacities,
  destination headers and numbered group placeholders before allocation.
  Checked arithmetic and fallible exact reservations retain typed failures.
- Three small class-item boundary tests and the full construct suite pass.
  Initial Rust literals share the ordinary item counter; the closing delimiter
  is not an item. The existing empty-positive-class semantic refusal remains.
- Independent static review covers parser/lowering/Unicode handling,
  conversion/diagnostics/analysis, and repository integration. The class-item
  counting finding was corrected and passed re-review.

The reviewed parser blob is `5b21321f34cbf6f6f1ec34b1c043e162b9928bf8`;
the conversion implementation blob is `c2d2dfedfafba3591b3dec94721a5694cb6e13ee`.
Specifications precede both extraction and the class-item correction.

## Qualification scope

The BUILD runs default tests and their bounded in-repository campaigns. Tests
marked ignored remain ignored, including external Node/PCRE2 oracle runs and
longer local campaigns. Those are not counted as passed here. Windows BUILD
has been reviewed but is not executed on this Linux host; PR CI supplies that
platform check. The parent VM and its separately landed performance changes
have their own qualification evidence.
