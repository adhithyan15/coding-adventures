## Unreleased — redirect line endings

### Fixed

- A CR LF in a `redirect` target or a `with_header` value no longer reaches the
  wire; the server sends a bare 500 (see `embeddable-http-server`).
