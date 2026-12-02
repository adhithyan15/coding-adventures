### Changed

- **PF-015: the README's numbers are now checked, and build docs moved.** The
  reviewer-first README itself landed in #20701. This change makes its
  "By the numbers" table generated and checked:
  `code/scripts/readme_stats.py --check` fails if the table between the
  `readme-stats` markers differs from `code/sites/data/portfolio-stats.json`;
  `--write` regenerates it. The long Build System and CI material moved into
  `code/programs/go/build-tool/README.md`.
