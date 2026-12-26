### Fixed — security review findings before first release

- A member read inside a layout expression (`bodies[i].length`) is refused.
- Diagnostics escape the file path as well as the message, and everything
  outside printable ASCII; findings are capped at 50 per file.
- `mosaic.role` is skipped only inside the prelude; `--|` after code is refused.
- Long export lists are no longer quadratic.
- New `--require-base`. `git` runs without the caller's `GIT_DIR`,
  `GIT_CONFIG*` and similar, with `--no-replace-objects` and
  `--end-of-options`.
