---
category: Testing & coverage
---

# A negative control must first observe that the attack works with this host's tool before it demands to be fooled

**What went wrong.** `TestRealGitGraftsCannotHideACommit`, in
`go/source-control-git`, plants `.git/info/grafts`. It then requires the
adapter's command, minus `GIT_GRAFT_FILE`, to be fooled. The test came in
with #21859, whose CI had no macOS build. It first ran on macOS in #22198,
and failed there:

```
negative control was not fooled, so this test proves nothing: "A\x00x.txt\x00A\x00y.txt\x00"
```

The macOS runner's Homebrew git 2.56.1 does not read `info/grafts` at
all. Grafts are deprecated, and some builds drop them. The Linux runner's
2.56.1 and Ubuntu's 2.43 still read them. On a git that ignores grafts the
attack does not exist, so the control cannot be fooled.

**Fix.** Before demanding that the control be fooled, ask git, outside the
adapter, which parents it now sees for the grafted commit (`rev-list
--parents -n 1`). Read stdout only: a git that honours grafts also prints a
deprecation hint on stderr. Only when the graft took is the negative
control required. Otherwise, log that the trap cannot be set and still
check the adapter's answer.

**Do differently.**
- Split a trap test into three steps:
  1. prove the trap is set, by observing the tool's behaviour;
  2. require that the unprotected command is fooled;
  3. require that the protected command is not.
- Decide step 1 from behaviour, never from a version number or a message
  (see the lesson on hardening tests and git's wording).
- Validate the trap itself (well-formed contents, distinct ids) before
  reading "git did not apply it" as "git cannot be attacked this way";
  otherwise a broken trap silently turns the control off. Report the
  cannot-attack case as a visible SKIP, after the protected assertion ran.
- Keep stderr out of any comparison that decides whether a check runs.
- A package whose tests were never run on a platform has not passed there.
  The first PR that touches it will find out.
