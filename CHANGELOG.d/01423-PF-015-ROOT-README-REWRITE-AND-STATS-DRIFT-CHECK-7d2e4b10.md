### Changed

- **PF-015: root README rewritten as a reviewer-first front door.**

The root `README.md` drops from 665 to about 200 lines: pitch, link row, a
generated evidence table, "If you have ten minutes" (five runnable commands),
product lines, the big picture, Learn, and a short Build and CI section. The
long Build System and CI sections moved into
`code/programs/go/build-tool/README.md`. The License section now says MIT for
code and CC BY-SA 4.0 for content, pointing at `LICENSE` and `LICENSING.md`.

- Added `code/scripts/readme_stats.py`: `--check` fails if the README evidence table
  differs from `code/sites/data/portfolio-stats.json`; `--write` regenerates it.
  Wired into the `contracts` CI job with `test_readme_stats.py`.
