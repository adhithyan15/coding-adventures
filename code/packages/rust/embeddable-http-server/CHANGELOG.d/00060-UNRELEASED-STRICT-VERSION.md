## Unreleased — strict HTTP version

### Fixed

- Strict framing took `HTTP/01.1` or `HTTP/+1.1` for 1.1. It now accepts only
  `HTTP/1.0` and `HTTP/1.1`, as written.
