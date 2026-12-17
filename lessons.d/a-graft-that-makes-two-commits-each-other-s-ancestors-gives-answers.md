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
