### Fixed — a --package-manifest that does not load stops the build

A manifest named by `--package-manifest` that could not be read or parsed
was dropped, silently or with a warning, and the build went on without it.
So a misspelled key, which the reader refuses by name, never reached the
author. It now prints the error and exits 1, on every backend.

Tests: `tests/manifest_errors.rs`.

