## Unreleased - BUILD files are read safely and bad targets stop the run

### Changed

- BUILD files are read by discovery, the Starlark evaluator, the platform
  overlays and the validators through `internal/buildfile`: confined with
  `os.Root`, regular files only, at most 1 MiB. A BUILD file that escapes the
  tree, is a FIFO or is too large now stops the run; before, it was followed,
  blocked forever or was read in full.
- A valid Starlark BUILD file whose `_targets` cannot be extracted is now an
  error. Only a syntax error falls back to reading the file as shell.
