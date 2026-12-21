# Changelog -- adj109 adjrun

## 0.1.0 (2026-12-17)

* First version: read an Adj-Lang program on stdin, answer every query, and print the
  sorted ground answers. Refuse on a compile error or a truncated search.
* BUILD runs `cargo fmt --check`, clippy with `-D warnings`, and the 5 unit tests, so the
  repository's build tool discovers and checks the crate.
