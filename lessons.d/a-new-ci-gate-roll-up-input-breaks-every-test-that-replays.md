---
category: CI & GitHub Actions
---

# A new ci-gate roll-up input breaks every test that replays the roll-up

PR #21105 added `BUILD_TOOL_SOURCE_REGISTRY_REQUIRED` to the `ci-gate` roll-up in `.github/workflows/ci.yml`. It is a new selector, and the roll-up deliberately fails closed when the selector is missing.

Two test files replay that roll-up script with a hand-built environment: `test_neural_framework_ci_gate.py` and `test_go_build_tool_native_resolver_ci.py`. Their environments lacked the new variable, so ten subtests failed in "Repo-wide metadata contracts". The PR's own selector tests were green, because they cover a different file.

The fix was to set the new selector in every replayed environment and to add the new dimension to the consumer case matrix.

Before pushing a change to the roll-up, search every test that replays it:

    git grep -l 'CONSUMER_VALIDATION_RESULT\|_REQUIRED=' code/scripts/tests

Then run those tests, not just the one that owns the new selector.
