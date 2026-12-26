## Summary

CI-S18 writes down the warehouse pattern for working while the free-plan Actions queue is saturated. Finished work is committed locally as PR-ready shelves, recorded in a local ledger, and built on. Shelves are delivered oldest-first when queued runs drop under 50, at most two per opening, each re-checked alone on current main. Backup pushes to warehouse/ refs cost no CI: no workflow triggers on pushes to non-main branches.

CLAUDE.md and AGENTS.md point to the spec, and a lesson records why it was written.


🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b
