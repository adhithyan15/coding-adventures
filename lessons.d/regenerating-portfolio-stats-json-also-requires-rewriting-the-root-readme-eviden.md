---
category: CI & GitHub Actions
---

# Regenerating portfolio-stats.json also requires rewriting the root README evidence table

**What went wrong.** Portfolio pass 6 (#21748) regenerated
`code/sites/data/portfolio-stats.json` with `portfolio_stats.py --out`
and confirmed `portfolio_stats.py --check` passed. CI's "Repo-wide metadata
contracts" job then failed in `test_readme_stats`: the root `README.md`
carries an evidence table between `<!-- readme-stats:begin -->` and
`<!-- readme-stats:end -->` that must equal the stats JSON, and nothing in
the stats script rewrites it.

**Fix.** Run `python3 code/scripts/readme_stats.py --write` after any
stats regeneration and commit `README.md` alongside the JSON.

**Do differently.** Treat the stats refresh as three commands, not one:

```
python3 code/scripts/portfolio_stats.py --out code/sites/data/portfolio-stats.json
python3 code/scripts/readme_stats.py --write
python3 code/scripts/portfolio_stats.py --check && python3 code/scripts/readme_stats.py --check
```

A green `portfolio_stats.py --check` says nothing about the README.

**Two more traps found while fixing it.**

1. *Shallow clones undercount.* This session's clone was shallow, so
   `git rev-list --count` saw 19,056 commits where CI's full clone
   (`fetch-depth: 0`) saw 19,140, and `portfolio_stats.py --check` failed
   only in CI. Check `git rev-parse --is-shallow-repository` and run
   `git fetch --unshallow origin main` before generating stats.
2. *The package data's release gate is more than one file.* Since #21385
   `release_gate.py` imports its sibling `ver35_candidate`.
   `portfolio_packages.py` snapshotted only the gate file, so under
   `python3 -I` (how the portfolio check runner invokes it) every release
   tier became "could not be loaded" and the check failed. Without `-I`
   it imported the *live* sibling rather than the one at the recorded
   commit. The loader now snapshots the gate's sibling imports from the
   same commit, transitively. Before committing generated data, run each
   `--check` the way the runner does: `python3 -I`.
