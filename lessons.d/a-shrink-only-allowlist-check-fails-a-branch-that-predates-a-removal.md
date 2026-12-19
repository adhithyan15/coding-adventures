---
category: CI & GitHub Actions
---

# A shrink-only allowlist check fails a branch that predates a removal on main

`third_party_dependency_policy.py check --base-ref origin/main` compares the
branch's allowlist with the *current* main. After #21640 removed `jest` from
`npm-tool-allowlist.json` on main, every open branch that had merged main before
it failed `Repo-wide metadata contracts` with "the approved dependency set may
only shrink: jest", although none of them touched the file.

Fix: merge origin/main into the branch. The check then passes.

Do differently: when a repo-wide check that diffs against origin/main fails on
a file the branch never touched, first diff that file between HEAD and
origin/main. A recent removal on main is the usual cause, and merging main fixes
it.
