---
category: Workspace & package metadata
---

# Verify selected root files after sparse worktree materialization

A no-checkout worktree had a full index matching its exact source commit, but
after sparse initialization and selection, `AGENTS.md` and `CLAUDE.md` remained
absent and appeared as unstaged deletions. The clean-tree gate stopped before
any branch merge; index initialization alone was not a materialization proof.

Record the exact initial state, restore only the known missing selected files
from the verified source commit, and require both a matching index tree and a
clean working tree before continuing. Never stage the apparent deletions or
commit an incompletely materialized checkout.
