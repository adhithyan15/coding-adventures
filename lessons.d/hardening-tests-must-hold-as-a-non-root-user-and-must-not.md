---
category: Testing & coverage
---

# Hardening tests must hold as a non-root user and must not depend on git's wording

**What went wrong.** The hardened-git tests passed locally (root, git
2.43) and failed on CI (a non-root runner, git 2.56.1), in two ways:

- **Permissions.** The commit-graph forger wrote over
  `.git/objects/info/commit-graph`, which git creates as `0444`. Root
  ignores file modes, so this only failed on CI, with EACCES.
- **Wording.** The fetch test proved *why* git failed by matching "lazy
  fetching disabled". Git 2.56 refuses under `GIT_NO_LAZY_FETCH` without
  printing that, and reports only `unable to read tree <id>`. The layer
  test was worse. It read "no message" as "this git predates the
  variable" and skipped, so on 2.56 the check silently never ran. (Ubuntu's
  2.43 has the variable backported, which is why it passed locally.)

**Fix.**
- Make the file writable before forging it.
- Prove the cause by something git cannot reword: the dropped object's id
  in stderr.
- Skip the old-git case only on evidence that the git is old (the trap
  actually ran), never on a missing message, and say so when skipping.
- Add a control that the hardening minus both fetch layers does fetch, so
  each single-layer refusal is attributable to that layer.

**Do differently.**
- Run any test that writes into a repository git created as an
  unprivileged user before pushing, with the trap tests and their negative
  controls included: `setpriv --reuid=65534 --regid=65534 --clear-groups`
  on the compiled test binary or a pytest run, from a directory `nobody`
  can reach.
- When a test reads a tool's message to decide whether to assert or to
  skip, ask what happens when the next version rewords it. A skip must be
  triggered by observed behaviour, not by absent text.

