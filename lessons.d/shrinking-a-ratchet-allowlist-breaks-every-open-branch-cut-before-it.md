---
category: CI & GitHub Actions
---

# Shrinking a ratchet allowlist breaks every open branch cut before it

**What happened.** #21640 removed `jest` from
`code/specs/data/third-party-dependencies/npm-tool-allowlist.json`. That is a
ratchet: `third_party_dependency_policy.py check --base-ref origin/main` rejects
any entry the PR's checkout has but `origin/main` does not ("The approved
dependency set may only shrink"). CI runs the check on the PR *head*, not on a
merge with main, so every branch cut before #21640 still carried `jest`, and the
check saw it as re-adding a dependency. Nine unrelated open PRs (Java/Kotlin
test migrations, portfolio pages) went red on "Repo-wide metadata contracts" at
once, with a diff that never touched npm.

**Fix.** Merge `origin/main` into each affected branch. Re-run the policy
locally first (`python3 code/scripts/third_party_dependency_policy.py check
--ecosystem npm-tools --base-ref origin/main`), then push.

**Do differently.**
- When a "may only shrink" check fails on a PR that doesn't touch the
  allowlist, check main's recent history for a removal before reading the diff.
  The cure is a merge, not an edit.
- When you land a removal from any ratchet allowlist (npm-tools, cargo, npm,
  silent-skips), expect every open branch to need main merged. If you own open
  PRs, merge main into them right after the removal lands, instead of waiting
  for each to fail in the queue.
- The same applies to the other exact ratchets (B06 inventories, CI-S15
  allowlist). Stale-entry checks fail in the other direction: an old branch that
  fixes a site can no longer delete an entry that main already removed.
