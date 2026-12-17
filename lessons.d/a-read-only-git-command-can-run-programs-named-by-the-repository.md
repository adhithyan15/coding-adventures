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
- **`remote.<name>.uploadpack`, `core.sshCommand`, `core.alternateRefsCommand`
  and credential helpers:** in a repository that declares
  `extensions.partialClone`, a diff that needs a missing object fetches it
  on demand, which runs these.
- **`diff.submodule=diff`:** a patch diff of a submodule starts a child
  `git diff` inside the submodule. That child does not inherit
  `--no-ext-diff`, and it reads the submodule's own config.

Any earlier build step with write access to the checkout can plant one. The
build tool's next "read" then runs it with the build tool's authority. Two
cases were found this way, both in the Go build tool:

- `ci_workflow.go` ran an unhardened patch-mode diff (#21793).
- The BUILD-front `-G` pass ran textconv.

**The fix.** Send every git command through one helper (`internal/gitexec`
in the Go tool). The helper:

- prepends `--no-pager` and the `-c` settings `core.fsmonitor=false`,
  `core.hooksPath=/dev/null`, `diff.submodule=short`,
  `core.alternateRefsCommand=`, `credential.helper=` and `core.askPass=`.
  Command-line `-c` outranks every config file and reaches child gits; flags
  do not reach them.
- adds `--no-ext-diff --no-textconv --submodule=short` to every `diff`;
- sets `GIT_NO_LAZY_FETCH=1` and an empty `GIT_ALLOW_PROTOCOL`.

Do not allow even an https-only lazy fetch. The second version of the fix
did, because CI checks out a `blob:none` partial clone and a patch diff
needs the blobs. Review then showed the repository still picks the fetch's
destination and steers the https session through `http.*` keys:
`http.cookieFile` plus `http.saveCookies` overwrote an arbitrary file, and
`http.curloptResolve` plus `http.sslVerify=false` sent the operator's
global `extraHeader` token to another host. Forbid every fetch, and have
the workflow fetch the needed blobs (a plain `git diff --stat` over the
needed paths) before the build tool runs, under the workflow's authority.

Also make callers fail closed when git cannot answer. The empty patch read
as "no toolchain changed". "Exit code 0" is not "answered": repository
config can also change *what* git prints. `color.diff=always` prefixes every
line with an escape, and a `-diff` attribute prints "Binary files differ",
so a parser looking for `+`/`-` lines sees none. Pass `--no-color --text`,
and treat a file header with no hunk as unreadable. `core.worktree` aimed at
a parent directory (plus `diff.relative`) empties every answer with exit 0;
pin `--work-tree=.` and pass `--no-relative`. `diff.interHunkContext` fuses
nearby hunks even under `--unified=0`, so a toolchain line in one hunk
vouches for a shared edit in the next; pass `--inter-hunk-context=0`. And
`.git/info/grafts` rewrites ancestry, so the merge base moves past committed
changes and the diff drops them; set `GIT_GRAFT_FILE=/dev/null` next to
`GIT_NO_REPLACE_OBJECTS=1`. A planted `.git/objects/info/commit-graph`
records a commit's tree, and git believes it without checking the file's
checksum: pass `-c core.commitGraph=false` and set
`GIT_TEST_COMMIT_GRAPH=0`, which would otherwise turn it back on. Each of
these was found by a review, after the previous round "passed": list the
repository's info files (`info/grafts`, `objects/info/*`, `shallow`) as
inputs, not just its config. Know where that stops: pack `.idx` and
`multi-pack-index` files, alternates and loose objects can swap objects
too, and no setting closes them, so a `.git` written by someone else can
always make a diff say less; what the hardening keeps is "no program, no
fetch". A test that only checks "full rebuild" cannot
see these when the fallback also answers "full rebuild": check that the
patch was really read.

A ratchet test then fails on any other `exec.Command("git", ...)`.

**What to do differently.**

- Treat every external tool's per-repository configuration as untrusted
  input, even for commands that "only read".
- Prove each hardening flag with a real planted trap, and with a negative
  control showing that the trap fires without the flag. Two flags in this fix
  only proved necessary once a control showed `-G` running textconv, and a
  diff lazily fetching.
- The same hole exists in the other language build tools (#21847).
