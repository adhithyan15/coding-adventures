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

**It recurred one prefix later.** With `.lua/` ignored, the next macOS run of
the same PR failed on `?? .luarocks/bin/busted`: `leafo/gh-actions-luarocks`
installs into `.luarocks` in the workspace by default. Fixing only the path in
the first error cost a full CI cycle (hours, with macOS runner backlog). When
you add an ignore rule for one in-checkout toolchain, grep the workflow for
every action or script that writes under `$GITHUB_WORKSPACE` (`--prefix`,
`path:`, actions with an install-path input and its default) and ignore them
all in one change. The guard's preview is cut at 1024 characters, so the first
error may not name every directory.

**And once more, for build output.** The next run failed on
`code/programs/haskell/build-tool/dist-newstyle/`: CI builds the language build
tools inside the checkout, and only `code/packages/haskell/.gitignore` ignored
`dist-newstyle/`; `code/programs/` had no such rule. The end-of-job disk-usage
listing (`code/scripts/ci/disk-watch.sh`, "largest directories under code/")
names every big in-tree directory, so check each against
`git check-ignore --no-index <dir>/x` in one pass instead of reading only the
guard's 1024-character preview. Root-level generic rules (`dist-newstyle/`,
`.stack-work/`, `zig-out/`, ...) now cover programs as well as packages.

**Fourth round: `cover_db/`.** When the guard's status preview says
"up to 1024 of N characters" with N under 1024, the list is complete; the
last round was a Perl Devel::Cover `cover_db/` at the repository root, now
ignored everywhere.
