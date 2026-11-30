---
category: CI & GitHub Actions
---

# A workflow test must execute the embedded language payload, not its shell wrapper

A D199 regression test extracted the body of a workflow step containing
`python3 - <<'PY'`, then passed the entire shell here-document command to
`python -c`. The valid production step failed with a Python syntax error before
any selector checks ran.

When testing a script embedded in a workflow, first extract the `run: |` shell
block, then extract the here-document payload before invoking its interpreter.
Keep shell-wrapper behavior in a separate test if it is itself part of the
contract.
