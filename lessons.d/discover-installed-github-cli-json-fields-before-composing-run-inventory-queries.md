---
category: CI & GitHub Actions
---

# Discover installed GitHub CLI JSON fields before composing run inventory queries

Before recording a workflow-run inventory, I passed `attempt` to `gh run list
--json`. The installed CLI rejected that field locally; its supported fields
included `databaseId`, `headSha`, `headBranch`, `event`, `createdAt`, `status`,
`conclusion`, `number`, and `url`, but not `attempt`. The failure occurred
before any workflow dispatch request. When the inventory requires the run
attempt, do not silently omit it or retry with guessed fields.

For a separately authorized read-only inventory, use the paginated Actions
workflow-runs REST response filtered by the exact branch and
`workflow_dispatch` event. The REST run object exposes `run_attempt`; retain
the complete paginated response and derive run ID, attempt, head SHA, event,
branch, status, and timestamps from that response. Keep a failed local
inventory query distinguishable from an ambiguous workflow write, and honor
any release instruction to stop on setup errors.
