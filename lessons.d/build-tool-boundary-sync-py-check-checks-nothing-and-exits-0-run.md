---
category: CI & GitHub Actions
---

# build_tool_boundary_sync.py --check checks nothing and exits 0: run build_tool_conformance.py sync-boundary --check

Two branches passed `python3 code/scripts/build_tool_boundary_sync.py --check`
locally and then failed CI. That file is a helper module with no command line,
so it exits 0 without checking anything. The check CI runs is
`python3 code/scripts/build_tool_conformance.py sync-boundary --check`.

Take local pre-push commands from `.github/workflows/ci.yml`, and treat a check
that printed nothing and did nothing as failed, not passed.
