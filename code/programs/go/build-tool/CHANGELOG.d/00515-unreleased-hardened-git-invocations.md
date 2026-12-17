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
  - `-c core.fsmonitor=false`
  - `-c core.hooksPath=/dev/null`
  - `-c diff.submodule=short`, so a submodule diff starts no child `git diff`
    that would read the submodule's own config without `--no-ext-diff`
  - `-c core.alternateRefsCommand=`, which a lazy fetch in a repository with
    alternates otherwise runs
  - `-c credential.helper=` and `-c core.askPass=`
- It adds `--no-ext-diff --no-textconv --submodule=short` to every `diff`.
- It appends these variables to the inherited environment:
  - `GIT_ALLOW_PROTOCOL=https`: CI's `blob:none` partial clone still
    lazy-fetches the blobs a patch diff needs, but only over https, never
    the file, ssh or ext transports that run `remote.*.uploadpack` or
    `core.sshCommand`
  - `GIT_TERMINAL_PROMPT=0`
  - `GIT_OPTIONAL_LOCKS=0`

Command-line `-c` settings and these variables take precedence over
repository configuration. The `-c` settings also reach the child processes
git starts. The user's own system and global configuration (for example
`safe.directory`) are still read.

`AnalyzeCIWorkflowChanges` now fails closed. If git cannot produce the
`ci.yml` patch, every toolchain is selected. Before this change an
unreadable patch read as "no toolchain-scoped change".

Tests:

- Real-git tests through the build tool's own entry points. Each has a
  negative control showing that the unhardened command trips the trap:
  - `diff.external`, `core.fsmonitor` and textconv, through
    `GetChangedFilesWithStatus` (including the BUILD-front `-G` pass) and
    `getFileDiff`;
  - a partial clone with a missing tree and a planted upload-pack over the
    file transport;
  - a lazy fetch that is allowed to proceed while
    `core.alternateRefsCommand`, `credential.helper` and `core.askPass` are
    planted;
  - `diff.submodule=diff` with a planted `diff.external` in the submodule's
    own config;
  - fail-closed toolchain selection when the patch cannot be read.
- A ratchet test fails if any non-test file outside `internal/gitexec` calls
  `exec.Command("git", ...)`. A planted call confirmed it works.

The neutral, injected source-control port (`go/source-control`, KILN19)
replaces this package once change detection is routed through it (#21781).
