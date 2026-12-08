---
category: CI & GitHub Actions
---

# A BUILD step that regenerates a committed file must leave the checkout clean, or a later harness that refuses a dirty tree fails

**What went wrong.** PR #21049 changed `rust/sha256` test harnesses, so the affected set pulled in `dart/sha256-native` and `rust/fixed-point`. After 3h45m, the macOS build failed in an unrelated package, `rust/board-vm-bluetooth`. Its pinned-source check (BVMS58) refuses to run when `git status` is not clean, and two earlier builds had dirtied the checkout:

- `dart/sha256-native/tools/run-tests.sh` runs `cargo build` in a standalone `[workspace]`. That writes a `Cargo.lock`, which nothing ignored.
- `rust/fixed-point/BUILD` runs `ca-assurance-report --generate`, which rewrites the committed `assurance_report.json`. The copy on main was stale: #20824 changed the report wording without regenerating it.

Neither package failed, so the cause showed up only in whichever later package checks for a clean tree. The Linux shards passed, presumably because those packages ran in a different shard or order; that was not verified.

**The fix.** Add `/Cargo.lock` to the native package's `.gitignore`, which is fine because all its dependencies are path crates. Commit the regenerated report. The other 50 reports with the same stale wording are tracked in an issue.

**Do differently:**
- A change to a generator's output text, here the wording in `ca-assurance-report`, must regenerate every committed copy in the same PR.
- A BUILD step that writes into the source tree must write only ignored paths, or a file that is byte-identical to the committed one.
- When a CI failure names a "dirty checkout", read the file list in the error first. The packages that wrote those files are the cause, not the one that refused.

**It happened again on #21047.** The macOS shard built about 40 `typescript/forme-*` packages. `forme-capability` has no `.gitignore`, and its `tsconfig.test.json` writes `dist-test/`. The untracked output made BVMS58 refuse to run, in a PR that touched only `rust/gate-netlist-format`. Fixing one package at a time does not scale: many forme packages lack the ignore. The fix was to add `dist-test/` to the root `.gitignore`, beside `dist/` and `coverage/`, which are already there. When a tool's default output directory is used across many packages, ignore it once at the root.
