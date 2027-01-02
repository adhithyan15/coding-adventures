### Release TaskApp pins pytest to an exact version

- `.github/workflows/release-task-app.yml` installed `pytest==9.0.3` with a
  bare `pip install`, which took its dependencies from whatever index
  versions were current that day and checked no hashes.
- The job now installs `uv` with the repository's first-party
  `./.github/actions/setup-uv` action, at the version (`0.13.7`) that `ci.yml`
  uses, so no third-party action is added to this release workflow. This
  depends on the change that adds that action
  (`claude/setup-uv-chrome-first-party`). The step then runs
  `uv pip install --system --require-hashes --only-binary=:all:
  pytest==9.2.0` with `UV_CONSTRAINT` pointing at
  `code/specs/data/third-party-dependencies/python-constraints.txt`. That file
  is the repository's generated pin set; it lists sha256 hashes for pytest
  9.2.0 and its runtime dependencies (`iniconfig`, `packaging`, `pluggy`,
  `pygments`), and uv verifies them on install.
- `--require-hashes` makes a package with no listed hash an error.
  `--only-binary=:all:` closes a fallback seen with uv 0.13.7: when the
  wheel's hash did not match, uv built the source archive instead, with build
  tools that the constraints file does not pin.
- The version moves from 9.0.3 to 9.2.0 to match the pin the repository
  already generates. No other workflow line changed.
- `UV_CONSTRAINT` is passed through `env:`, and the workflow path is never
  interpolated inside `run:`.
