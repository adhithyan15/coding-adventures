---
category: Testing & coverage
---

# A graft that makes two commits each other's ancestors gives answers that depend on commit timestamps

**What went wrong.** The build tools' grafts tests wrote one graft line,
`base X`, where X was the branch's first commit. X's real parent is base, so
base and X became each other's ancestors.

Git's merge-base walk orders commits by date. With every commit in the same
second, plain git found X as the merge base and hid X's change, so the
negative control passed. Let a second boundary fall between the commits,
and the same git answered "no merge base" (exit 128), so the control failed.
The Perl port's test failed once in five runs this way. The Go, Python,
Ruby, TypeScript and Rust ports carry the same graft.

**The fix.** Give X base's old parent P as well:

```
base X
X P
```

The grafted history is then a plain chain, `P <- X <- base`, with HEAD on X.
Plain git finds X as the merge base whatever the dates are. A shell check
with commits one second apart confirmed it.

**What to do differently.**
- A forged history in a test must stay a DAG unless the cycle is the thing
  under test.
- If a test's control can depend on timestamps, run it across a second
  boundary (add `sleep 1` between commits) before trusting it, or pin
  `GIT_AUTHOR_DATE` and `GIT_COMMITTER_DATE`.

**It happened again (#22497).** The Rust build tool still had the one-line
graft, in `src/gitexec_tests.rs` and `tests/hardened_git_cli.rs`. On the
macOS runner the CLI test's plain git listed both packages, so the negative
control failed. Another grafts test in the same job passed on the same git,
which points to the cycle rather than a git that ignores grafts. Both Rust
fixtures are now DAGs. When base is a root commit there is no P: graft X to
no parents (`base X` and then `X` alone on its own line). The Rust CLI also
gained a `git replace --graft` twin whose negative control is unconditional.
Since 2026-12-22 the one-line form is still in
`go/build-tool/internal/gitdiff/hostile_config_test.go`,
`ruby/build-tool/test/test_git_exec.rb` and
`go/source-control-git/ancestry_test.go`.
