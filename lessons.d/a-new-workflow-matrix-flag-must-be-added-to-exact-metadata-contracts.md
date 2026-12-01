---
category: CI & GitHub Actions
---

# A new workflow matrix flag must be added to exact metadata contracts

The adaptive PR-sharding workflow added an explicit `pr_shard: false` value to
the ordinary Windows matrix row. The Elixir Windows metadata audit still
expected the previous exact row, so the contracts job failed even though the
runner remained `windows-2025` and Windows was still unsharded.

Fix: update the expected row to include the new false value and keep checks for
the runner, setup action, SDK versions, and enabled Windows steps intact. Add
focused mutation cases for a true or missing flag and a changed runner.

Next time: when a workflow matrix gains a field, update exact metadata audits
and their negative cases in the same change. A required matrix flag is part of
the contract even when its value is false.
