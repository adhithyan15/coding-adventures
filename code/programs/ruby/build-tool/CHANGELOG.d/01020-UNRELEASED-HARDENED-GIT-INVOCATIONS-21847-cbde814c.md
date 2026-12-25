## Unreleased - hardened git invocations (#21847)

Ports the reviewed Go and Python design. Every git command the build tool
runs now goes through one helper, `BuildTool::GitExec`.

- **Nothing in the repository can make git start a program.** Every call
  passes `--no-pager --work-tree=.` and turns off `core.fsmonitor`,
  `core.hooksPath`, `core.alternateRefsCommand`, `credential.helper`,
  `core.askPass` and `core.commitGraph` (and silences
  `advice.graftFileDeprecated`). Diffs add `--no-ext-diff --no-textconv
  --submodule=short --ignore-submodules=none --no-color --text
  --no-relative --inter-hunk-context=0`. The environment sets
  `GIT_NO_LAZY_FETCH=1`, an empty `GIT_ALLOW_PROTOCOL`,
  `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`, `GIT_NO_REPLACE_OBJECTS=1`,
  `GIT_GRAFT_FILE=/dev/null` and `GIT_TEST_COMMIT_GRAPH=0`, and stdin is
  closed. A missing object is
  never fetched, over any transport: repository config would choose where
  the fetch goes and which `http.*` settings it uses.
- **Repository config cannot reshape what the diff says.**
  `--inter-hunk-context=0` stops `diff.interHunkContext` from fusing a
  toolchain-line hunk with a nearby shared `run:` edit, which would make
  the shared edit read as context of a toolchain-only hunk.
  `GIT_GRAFT_FILE=/dev/null` stops `.git/info/grafts` from moving the merge
  base past committed changes, which would drop them from the change list.
  `core.commitGraph=false` stops a planted `.git/objects/info/commit-graph`
  from swapping the tree git uses for a commit (git believes the graph
  without checking its checksum), which made the diff between two commit
  ids list nothing; `GIT_TEST_COMMIT_GRAPH=0` stops an inherited value from
  turning the graph back on. These cover repository config and info files;
  someone who can rewrite `.git` outright can still make a diff say less,
  though git still starts no program and fetches nothing.
  Each has a real-git test with a negative control showing an unhardened
  git is fooled.
- **The hardening tests hold on newer gits and for non-root users.** Git
  2.56 refuses a lazy fetch under `GIT_NO_LAZY_FETCH` without printing
  "lazy fetching disabled" and reports only the missing object, so the
  fetch tests prove why git failed by a stated refusal or by stderr naming
  the dropped tree. The lazy-fetch layer test skips only when the trap
  actually ran (a git without `GIT_NO_LAZY_FETCH`: before 2.44, unless backported); before, it also skipped silently on
  2.56. The commit-graph forger makes git's read-only file writable before
  writing it, so it works as a CI runner's user, not only as root.
- **Diffs are tree-to-tree only.** `GitExec.diff_commits` resolves each side
  with `rev-parse --verify --quiet --end-of-options <rev>^{commit}`, takes
  the merge base itself, and diffs the two object ids. A working-tree diff
  would run `filter.<driver>.clean`. Diff options come from an allowlist;
  `GitExec.run_git` runs only `rev-parse` and `merge-base`.
- **An unreadable `ci.yml` patch forces a full rebuild with every
  toolchain.** Unreadable means git failed, timed out (30 seconds; a FIFO
  `include.path` blocks forever), printed a file header with no hunk (binary
  attribute, mode-only edit), or printed nothing for a file it had listed.
  Before, each of these read as "no toolchain changed".
- **A full rebuild requested by `ci.yml` now plans every package.** Before,
  `build.rb` went on to map the other changed files to packages and, when
  `ci.yml` changed alone, planned nothing.
- `test/test_git_exec.rb` plants each trap in a hostile repository, checks
  that an unhardened git falls for it (the negative control), then checks
  that the build tool does not. Each layer is also tested on its own. A
  Ripper ratchet rejects any other way of starting a program outside
  `git_exec.rb` and `executor.rb`.

