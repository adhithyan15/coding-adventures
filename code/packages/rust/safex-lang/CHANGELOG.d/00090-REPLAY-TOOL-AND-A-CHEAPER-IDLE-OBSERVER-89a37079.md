## Replay tool and a cheaper idle observer

- The ignored test `replay_a_corpus` is now the `replay_corpus` example, so
  `cargo test -- --ignored` needs no environment variables. Without
  `SAFEX_FUZZ_REPLAY` and `SAFEX_FUZZ_TARGET`, or with an empty directory, it
  exits with status 2 and says why.
- Lowering no longer formats a branch name when nothing is observing (without
  the `observe` feature, always).
