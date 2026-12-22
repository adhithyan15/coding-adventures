- Assert that the spawned helper observes only the protocol variable, which this
  crate's suite never checked. `src/lib.rs` has always called `env_clear()` so a
  Tier 1 helper cannot read the daemon's secrets, tokens, or paths, but nothing
  tested it -- the sibling biometric and hardware-key adapters both assert it.
  Verified the check can fail: with `env_clear()` removed the helper panics and
  the provider surfaces `InvalidResponse`.
