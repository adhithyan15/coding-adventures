### Install uv and Chrome in CI with our own actions, not third-party ones

- All 8 uses of `astral-sh/setup-uv` call `.github/actions/setup-uv`, which
  installs uv 0.13.7 with `pip --require-hashes`. uv downloads are no longer
  cached between runs.
- All 4 uses of `browser-actions/setup-chrome` call
  `.github/actions/setup-chrome`, which downloads Chrome for Testing
  154.0.8037.92 and checks its SHA-256 before unpacking it. The replaced action
  did not check the archive.
- `check_release_workflow_actions.py` refuses both replaced actions in every
  workflow, and reviews local actions used by publishing workflows. It reads
  local actions at any depth under `.github/actions`, and refuses `${{ }}` in
  their `shell:` as well as their `run:`.
- `setup-chrome` needs Python 3.11 or later and says so, instead of failing
  with a traceback on an older one.
