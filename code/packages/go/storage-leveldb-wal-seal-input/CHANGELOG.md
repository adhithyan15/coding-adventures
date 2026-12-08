# Changelog

## Unreleased

- Compose pending and recovered immutable WAL runs with explicit sequence
  cutoff and complete physical retirement identities, including empty logs.
- Preserve point-read tie order and reject inputs beyond the standalone
  64-run merge bound without filesystem effects.
