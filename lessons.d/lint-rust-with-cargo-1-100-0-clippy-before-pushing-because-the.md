---
category: Rust
---

# Lint Rust with cargo +1.100.0 clippy before pushing, because the default local toolchain is older than CI's

PR #22869 (isolated-run) passed `cargo clippy --all-targets -- -D warnings`
locally and then failed `build (windows-2025)`. The local default toolchain
was stable 1.97; CI pins Rust 1.100.0 (`ci.yml`, `toolchain: "1.100.0"`),
whose clippy has a new lint, `chunks_exact_to_as_chunks`. It fired on
`text.chunks_exact(2)` in `src/record.rs`, and `-D warnings` made it an
error. Every test in the crate had passed on that same run: the failure was
the lint alone.

Fix: decode the hex pairs with `text.as_chunks::<2>()`, which yields
`[u8; 2]` pairs plus an empty remainder (the length is checked to be even
first). It is accepted by both toolchains.

Do differently: the CI toolchain is already installed in the cloud
container (`rustup toolchain list` shows `1.100.0-x86_64-unknown-linux-gnu`).
Before pushing Rust, run the lint with it:

```bash
cargo +1.100.0 clippy --locked --all-targets -- -D warnings
```

A clean result from the default toolchain says nothing about lints added
after it. To confirm the check can see the problem, put the old line back
and watch the same command fail before trusting a pass. This complements
the earlier lesson on `AtomicU64::fetch_update`, which hit the same
1.97-versus-1.100 gap through a deprecation instead of a new lint.
