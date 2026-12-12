---
category: CI & GitHub Actions
---

# Adding a CI step by editing ci.yml runs every gate; register portfolio checks in portfolio_checks.d instead

**What went wrong.** Four portfolio pull requests (#20591, #20596, #20635, #20664) each appended a step to the `contracts` job in `.github/workflows/ci.yml`. The build tool's CI-gate selection fails open on a workflow edit and runs **every** gate. So each of those PRs ran 34 jobs, including five macOS and three Windows jobs, while comparable PRs ran 6 to 8 Linux jobs. The repository is public on GitHub's free hosted runners: about 20 concurrent jobs, at most five on macOS. Those PRs waited most of a day, and several macOS jobs were cancelled after 5 to 10 hours without ever getting a runner. The PRs also all edited the same lines, so every merge left the others conflicting.

**Fix.** `code/scripts/portfolio_checks.py` runs every check registered as a JSON file in `code/scripts/portfolio_checks.d/`, and `ci.yml` calls it once.

**Do differently.** To add a repository-wide Python check, add a file to `portfolio_checks.d/`; do not edit `ci.yml`. Before touching `ci.yml` or `code/specs/data/ci-gates.json` for any reason, expect the full matrix, and batch such edits into as few PRs as possible.
