## Unreleased - hardened git invocations (#21847)

Ports the reviewed Go, Python, Ruby and TypeScript design. Every git
command the build tool runs now goes through one module, `src/gitexec.rs`.

- **Nothing in the repository can make git start a program.** Every call
  passes `--no-pager --work-tree=.` and turns off `core.fsmonitor`,
  `core.hooksPath`, `core.alternateRefsCommand`, `credential.helper`,
  `core.askPass` and `core.commitGraph` (and silences
  `advice.graftFileDeprecated`). Diffs add `--no-ext-diff --no-textconv --submodule=short
  --ignore-submodules=none --no-color --text --no-relative
  --inter-hunk-context=0`. The environment sets `GIT_NO_LAZY_FETCH=1`, an
  empty `GIT_ALLOW_PROTOCOL`, `GIT_TERMINAL_PROMPT=0`,
  `GIT_OPTIONAL_LOCKS=0`, `GIT_NO_REPLACE_OBJECTS=1`,
  `GIT_GRAFT_FILE=/dev/null` and `GIT_TEST_COMMIT_GRAPH=0`, and stdin is the
  null device. A missing
  object is never fetched, over any transport: repository config would
  choose where the fetch goes and which `http.*` settings it uses.
- **Repository config cannot reshape what the diff says.** `color.diff`,
  a `-diff` attribute, `core.worktree` with `diff.relative`,
  `diff.interHunkContext` (which fuses a toolchain-line hunk with a nearby
  shared `run:` edit), `.git/info/grafts` (which moves the merge base
  past committed changes) and a forged `.git/objects/info/commit-graph`
  (git takes a commit's tree from it without checking its checksum) each
  made a diff answer "nothing shared changed". Each now has a real-git test
  with a negative control. These cover repository config and info files;
  someone who can rewrite `.git` outright can still make a diff say less,
  though git still starts no program and fetches nothing.
- **The hardening tests hold on newer gits and for non-root users.**
  - Git 2.56 refuses a lazy fetch under `GIT_NO_LAZY_FETCH` without
    printing "lazy fetching disabled", and reports only the missing object.
    The fetch tests now prove why git failed either by a stated refusal or
    by stderr naming the dropped tree.
  - The lazy-fetch layer test skips only when the trap actually ran (a git
    without `GIT_NO_LAZY_FETCH`: before 2.44, unless backported), and says
    so when it does. Before, it also skipped silently on 2.56, so that
    layer went unchecked there. A new control shows the hardened git with
    both fetch layers off does fetch, so each layer's refusal is its own.
  - The commit-graph forgers make git's read-only file writable before
    writing it, so they work as a CI runner's user, not only as root.
- **Diffs are tree-to-tree only.** `diff_commits` resolves each side with
  `rev-parse --verify --quiet --end-of-options <rev>^{commit}`, takes the
  merge base itself, and diffs the two object ids. A working-tree diff
  would run `filter.<driver>.clean`. Diff options come from an allowlist;
  `run_git` runs only `rev-parse` and `merge-base`.
- **An unreadable `ci.yml` patch forces a full rebuild with every
  toolchain.** Unreadable means git failed, timed out (30 seconds; a FIFO
  `include.path` blocks forever), printed a file header with no hunk
  (binary attribute, mode-only edit), or printed nothing for a file it had
  listed. Before, each of these read as "no toolchain changed", and a
  blocked git hung the build tool. A blocked git costs one timeout, not one
  per step: the old two-attempt fallback (`base...HEAD`, then `base HEAD`)
  is gone, since `diff_commits` takes the merge base itself.
- `src/gitexec_tests.rs` plants each trap in a hostile repository, checks
  that an unhardened git falls for it, then checks that the build tool does
  not; each layer is also tested on its own. A lexer-based ratchet (test
  items skipped) rejects any other way of starting a program or loading
  foreign code (`Command`, `CommandExt`, `pre_exec`, `libc`, `nix`,
  `posix_spawn`, `execvp`, `asm`, `libloading`, `extern` blocks, a `"git"`
  literal, and `include!` or `#[path]`, which pull in code it would not
  read) in any file under `src/` other than `gitexec.rs` and `executor.rs`.
  A `#[cfg(test)]` on a field or parameter skips only that field, an
  escaped quote (`'\''`, `b'\''`) never closes a literal, and a test item
  whose end is never found is reported rather than skipped. `tests/hardened_git_cli.rs` runs
  the binary on scratch repositories and reads the plan it writes.

