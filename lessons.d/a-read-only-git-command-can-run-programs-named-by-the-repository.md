---
category: Security boundaries
---

# A read-only git command can run programs named by the repository's own config

**What went wrong.** The build tools treat `git diff` and `git ls-files` as
passive reads. They are not. A repository's own `.git/config` can name
programs that git then runs while reading:

- **`diff.external` and `diff.<driver>.command`:** a patch-mode diff such as
  `git diff --unified=0` runs them. `--name-only` and `--name-status` do not.
- **`diff.<driver>.textconv`** (selected through `.git/info/attributes` or
  `.gitattributes`): it runs on patch-mode diffs, and also on
  `git diff -G<regex>`, even with `--name-only`.
- **`core.fsmonitor`:** it runs when git consults the working tree.
- **`remote.<name>.uploadpack`, `core.sshCommand` and credential helpers:** in
  a repository that declares `extensions.partialClone`, a diff that needs a
  missing object fetches it on demand, which runs these.

Any earlier build step with write access to the checkout can plant one. The
build tool's next "read" then runs it with the build tool's authority. Two
cases were found this way, both in the Go build tool:

- `ci_workflow.go` ran an unhardened patch-mode diff (#21793).
- The BUILD-front `-G` pass ran textconv.

**The fix.** Send every git command through one helper (`internal/gitexec`
in the Go tool). The helper:

- prepends `--no-pager -c core.fsmonitor=false -c core.hooksPath=/dev/null`,
  because command-line `-c` outranks every config file;
- adds `--no-ext-diff --no-textconv` to every `diff`;
- sets `GIT_NO_LAZY_FETCH=1` and an empty `GIT_ALLOW_PROTOCOL`. Each is
  sufficient alone. Repository config can override `protocol.allow` but not
  the environment variable.

A ratchet test then fails on any other `exec.Command("git", ...)`.

**What to do differently.**

- Treat every external tool's per-repository configuration as untrusted
  input, even for commands that "only read".
- Prove each hardening flag with a real planted trap, and with a negative
  control showing that the trap fires without the flag. Two flags in this fix
  only proved necessary once a control showed `-G` running textconv, and a
  diff lazily fetching.
- The same hole exists in the other language build tools (#21847).
