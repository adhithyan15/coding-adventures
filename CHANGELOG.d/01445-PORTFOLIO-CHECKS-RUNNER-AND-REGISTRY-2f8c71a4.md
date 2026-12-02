### Changed

- **Portfolio checks run from one registry, not from ci.yml.**
  `code/scripts/portfolio_checks.py` runs every check in
  `code/scripts/portfolio_checks.d/` (one JSON file per check) from the
  `contracts` job; the benchmark-content guard, the privacy lint, the PF-003
  statistics drift check and the PF-015 README drift check moved there. Adding a check now adds one file and never edits
  `.github/workflows/ci.yml`. A ci.yml edit runs every CI gate, so such pull
  requests ran the full 34-job matrix with five macOS jobs, and parallel pull
  requests appending steps at the same place conflicted. The runner fails
  closed on a malformed, empty or unknown entry and only runs repository Python
  scripts or unittest files, never a shell or another program.
