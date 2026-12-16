---
category: CI & GitHub Actions
---

# Refresh stale PR checkouts after approved dependencies shrink

If metadata CI compares a pull request's candidate tree with `origin/main`, a synthetic merge built from an older main commit can retain a dependency that the current approved set has removed. The shrink-only check correctly reports that difference. Record the synthetic merge commit and parents, the policy command, and the reported dependency. Refresh the pull request against current main, preserve the approved-set reduction, and keep the policy check unchanged.
