# Hardened git invocations (#21793)

Every git command the build tool runs now goes through the new
`internal/gitexec` package. Before, the seven call sites each started `git`
themselves:
- the name-status diff and its two-dot fallback;
- the BUILD-front `-G` marker pass;
- the per-file `--unified=0` diff in CI-workflow toolchain detection;
- the three `ls-files` validators.

A repository's own `.git/config` could make those commands run programs:
- the patch-mode and `-G` diffs ran `diff.external` and textconv drivers;
- any of them could trigger `core.fsmonitor`;
- in a repository claiming to be a partial clone, a diff lazily fetched a
  missing object, which ran `remote.*.uploadpack`.

`gitexec.Command` closes all of these:

- It prepends these global options:
  - `--no-pager`
  - `--work-tree=.` (every caller runs git from the repository root), so
    `core.worktree` aimed at a parent directory cannot make every answer
    an empty subdirectory answer
  - `-c core.fsmonitor=false`
  - `-c core.hooksPath=/dev/null`
  - `-c diff.submodule=short`, so a submodule diff starts no child `git diff`
    that would read the submodule's own config without `--no-ext-diff`
  - `-c core.alternateRefsCommand=`, which a lazy fetch in a repository with
    alternates otherwise runs
  - `-c credential.helper=` and `-c core.askPass=`
  - `-c core.commitGraph=false`, so a planted
    `.git/objects/info/commit-graph` cannot swap the tree git uses for a
    commit (git reads it from the graph, not the commit object, and does
    not check the graph's checksum on load). In the two-dot fallback
    (`base HEAD`, used when the base shares no history) that made the
    change list come back empty with exit 0.
  - `-c advice.graftFileDeprecated=false`, because `GIT_GRAFT_FILE` makes
    git print a deprecation hint on every call
- It adds `--no-ext-diff --no-textconv --submodule=short` to every `diff`,
  plus:
  - `--ignore-submodules=none`, so repository config cannot hide a changed
    submodule;
  - `--no-color --text`, so `color.diff=always` or a `-diff`/binary
    attribute cannot turn the `ci.yml` patch into text with no `+`/`-`
    lines (which read as "nothing changed");
  - `--no-relative`, so `diff.relative` cannot narrow the change list;
  - `--inter-hunk-context=0`, so `diff.interHunkContext` cannot fuse two
    nearby `ci.yml` hunks into one whose toolchain line vouches for a
    shared `run:` edit.
- It appends these variables to the inherited environment:
  - `GIT_NO_LAZY_FETCH=1` and an empty `GIT_ALLOW_PROTOCOL`: git never
    fetches, not even over https, because the repository chooses a fetch's
    destination and steers its https session through `http.*` keys (a
    cookie file that overwrites any path; a resolver that sends the
    operator's credentials to another host). CI's detect job, a `blob:none`
    partial clone, now fetches the `ci.yml` and BUILD-front blobs in a
    workflow step before the build tool runs.
  - `GIT_TERMINAL_PROMPT=0`
  - `GIT_NO_REPLACE_OBJECTS=1`
  - `GIT_GRAFT_FILE=/dev/null`, so `.git/info/grafts` cannot rewrite
    ancestry and move the merge base past committed changes
  - `GIT_OPTIONAL_LOCKS=0`
  - `GIT_TEST_COMMIT_GRAPH=0`, because an inherited truthy value turns the
    commit-graph back on over `core.commitGraph=false`

These cover what repository configuration and info files can do. Someone
who can rewrite `.git` outright (refs, `packed-refs`, loose objects, which
git does not re-hash on read) can still make a diff say less; even then
git starts no program and fetches nothing.

Command-line `-c` settings and these variables take precedence over
repository configuration. The `-c` settings also reach the child processes
git starts. The user's own system and global configuration (for example
`safe.directory`) are still read.

`AnalyzeCIWorkflowChanges` now fails closed. If git cannot produce the
`ci.yml` patch, every toolchain is selected. That includes a diff that
runs past 30 seconds (new `gitexec.CommandContext`; a config include
pointed at a FIFO blocks forever) and a patch with a file header but no
hunk, such as a mode-only change. Before this change an
unreadable patch read as "no toolchain-scoped change".

Tests:

- Real-git tests through the build tool's own entry points. Each has a
  negative control showing that the unhardened command trips the trap:
  - `diff.external`, `core.fsmonitor` and textconv, through
    `GetChangedFilesWithStatus` (including the BUILD-front `-G` pass) and
    `getFileDiff`;
  - a partial clone with a missing tree and a planted upload-pack over the
    file transport;
  - a missing blob behind an https promisor remote pointed at a local
    listener, with `http.cookieFile`/`http.saveCookies` aimed at a victim
    file: an unhardened git connects, the build tool's git makes no
    connection and leaves the file alone;
  - a second layer: with fetching re-enabled in the test, a lazy fetch still
    runs none of the planted `core.alternateRefsCommand`,
    `credential.helper` and `core.askPass`;
  - `diff.submodule=diff` with a planted `diff.external` in the submodule's
    own config;
  - fail-closed toolchain selection when the patch cannot be read;
  - git's own stderr reason for each refused fetch, and each of
    `GIT_NO_LAZY_FETCH` and the empty `GIT_ALLOW_PROTOCOL` refusing alone;
  - `color.diff`, `color.ui`, `-diff` and a binary diff driver that cannot
    hide a shared `ci.yml` edit; a mode-only edit; a FIFO include that
    times out (Unix only); `core.worktree` aimed at the parent plus
    `diff.relative=true`, which empties a plain git's change list, `ci.yml`
    patch and `ls-files`.
- The hardening tests hold on newer gits and for non-root users.
  - Git 2.56 refuses a lazy fetch under `GIT_NO_LAZY_FETCH` without
    printing "lazy fetching disabled", and reports only the missing object.
    The fetch tests now prove why git failed either by a stated refusal or
    by stderr naming the dropped tree.
  - The commit-graph forger makes git's read-only file writable before
    writing it, so it works as a CI runner's user, not only as root. This
    was checked by running the test binary as `nobody`.
- A ratchet test fails if any non-test file outside `internal/gitexec` calls
  `exec.Command("git", ...)`. A planted call confirmed it works.

The neutral, injected source-control port (`go/source-control`, KILN19)
replaces this package once change detection is routed through it (#21781).
