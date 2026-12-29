## Unreleased sticky input refusal

### Fixed

- After `push` refuses a chunk with `LimitExceeded`, it refuses every later
  chunk until `reset` (#23707). A later chunk that fitted used to be accepted,
  leaving a hole in the token stream.
