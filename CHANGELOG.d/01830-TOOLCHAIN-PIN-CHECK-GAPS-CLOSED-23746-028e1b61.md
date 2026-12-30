### Close the gaps in the Rust toolchain pin check (#23746)

- `toolchain_pins.py` now recognises the local Rust and uv actions written in
  another case, with backslashes, or as a repository-qualified self-reference.
- It rejects `RUST_VERSION` or `RUSTUP_TOOLCHAIN` written to `GITHUB_ENV`,
  caps YAML merge-key expansion, and reads `run:` scripts (including composite
  actions) so inline or floating `rustup` and `cargo +X` choices must match the
  pin. The check reads text: it cannot see commands assembled at run time,
  scripts that `run:` starts, or third-party actions.
- `lang-runtime-safety.yml` still installed Rust 1.99.1 inline; it now installs
  the pinned 1.100.0.
