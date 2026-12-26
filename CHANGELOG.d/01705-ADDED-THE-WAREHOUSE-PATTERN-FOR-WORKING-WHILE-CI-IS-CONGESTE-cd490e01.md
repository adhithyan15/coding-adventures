### Added — the warehouse pattern for working while CI is congested

- **[CI-S18](code/specs/CI-S18-warehouse-pattern.md) formalizes the warehouse
  pattern.** While free-plan CI is congested, reviewed branches are pushed
  without PRs and stacked, and their PRs are opened first in, first out once
  fewer than 50 are open. A lesson and a `CLAUDE.md` Workflow bullet point to it.
