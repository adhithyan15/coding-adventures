### CI: split large incremental Windows PR builds into bounded shards

- The pull-request `build` matrix may now split the Windows leg into two or
  three `windows-2025 pr-shard-i-of-N` rows when the build tool's adaptive
  policy proves a useful split of the Windows affected set (see
  `code/specs/build-plan-sharding.md`, "Adaptive Windows pull-request
  sharding"). Small changes keep today's single `windows-2025` row unchanged.
  Pull requests have no macOS rows (#22594), so there is nothing to split
  there.
- The matrix planner revalidates the persisted Windows partition, keeps one
  row when the Windows package build step would not run, fails closed when
  detect and the plan disagree, and asserts exactly one primary Windows row.
- The nineteen package-independent Windows steps (ADJ, MSVC, VOS core
  runtime and its guard, Warrant, Swift, LANG, Venture, Mosaic XAML/WinUI,
  Windows-only Clippy) run only on the primary row: the unsharded row or
  Windows PR shard 0. Daily cross-OS full-build rows are unchanged.
- The CI gate requires the aggregate build to succeed when
  `windows_pr_sharded` is true.
- `code/specs/ci-gate-registry.md`: the VOS core rule now requires exactly
  one Windows row to run the native runtime, not exactly one unsharded row
  (owner decision, 2026-12-22).
- Contract updates: the OCAML03 matrix-planner digest, the Elixir Windows
  metadata audit (which now also pins the Windows shard row's runner, marker
  and index), the roll-up harnesses (`WINDOWS_PR_SHARDED=false` by default),
  and new split-Windows negative controls in `test_vos_core_windows_ci.py`.
