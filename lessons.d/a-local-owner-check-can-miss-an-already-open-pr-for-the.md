---
category: CI & GitHub Actions
---

# A local owner check can miss an already-open PR for the same workflow repair

While preparing a Books required-check repair, the local worktree and live-agent
inventory did not reveal an active author. A related PR, #21403, had already
been open since 16:35 UTC with the same runner-backed gate change; this repair
PR was opened later at 20:53 UTC. Because the open-PR and file-ownership search
was omitted, two branches edited the same workflow, contract test, and
specification. The overlap created avoidable merge conflicts and a redundant
production diff. This was an incomplete coordination check, not a platform
failure or a fault attributed to another contributor.

Before creating a branch for a shared CI or workflow repair, search related
open PRs and issues using the workflow path, job/check name, and governing spec
or test paths. Inspect each candidate's current head, base, and changed files;
local agents and worktrees do not enumerate hosted work. If the intended repair
is already active, coordinate with that owner and keep any additional branch
limited to reviewed unique work after integrating current main normally.
