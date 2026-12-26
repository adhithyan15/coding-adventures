## Unreleased

### Fixed
- An empty custom property (`--x:;`) sets the property to nothing, so
  `var(--x, fallback)` does not take its fallback (#23270).
