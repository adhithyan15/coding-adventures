---
category: CI & GitHub Actions
---

# CI toolchains installed inside the checkout must be gitignored or clean-checkout guards fail

**What went wrong (#21111, macOS).** `ci.yml` installs Lua with
`setup_lua.py --prefix .lua`, i.e. *inside* `$GITHUB_WORKSPACE`. `.lua/` was not
in `.gitignore`. When a PR's affected set contained both a Lua consumer and
`rust/board-vm-bluetooth` (pulled in here only because `Cargo.lock` changed),
the package's pinned-source guard in
`code/scripts/board_vm_bluetooth_write_controls.py` ran
`git status --porcelain --untracked-files=all`, saw `?? .lua/bin/lua`, and
refused with "candidate checkout has uncommitted or untracked inputs". All 29
tests had passed; only the guard failed. Re-running cannot help, because the
selection is deterministic.

**Fix.** Ignore the prefix: `/.lua/` in the root `.gitignore`. Ignored paths
are not listed by `git status --porcelain` (no `--ignored`), so the guard sees a
clean checkout again while still refusing real untracked inputs.

**Do differently.** Any CI step that installs a toolchain or cache under the
workspace (`--prefix .<tool>`, `path: .<tool>`) must add that directory to the
root `.gitignore` in the same change. Before you blame a flaky runner, look at
`Git status preview` in guard failures: untracked toolchain paths mean a missing
ignore rule, not a runner problem.
