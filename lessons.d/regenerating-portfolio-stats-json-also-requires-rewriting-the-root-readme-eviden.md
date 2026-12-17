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
