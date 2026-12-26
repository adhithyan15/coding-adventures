---
category: Rust
---

# Run cargo fmt on a brick model before brick-proofs gen, because the receipt digests the file's bytes

A brick's model file is hashed into the `spec` digest of its receipt. Running `cargo fmt` after
`brick-proofs gen` changes the bytes, and `check` and `conform` then fail with `receipt-stale`
(the message shows two lines that look alike until the far end). Order: edit, `cargo fmt`, `gen`.

Also: `cargo fmt` inside a crate that was never formatted (`ca-assurance-report`) rewrites many
unrelated files. Check `git status` after it and keep only your own.
