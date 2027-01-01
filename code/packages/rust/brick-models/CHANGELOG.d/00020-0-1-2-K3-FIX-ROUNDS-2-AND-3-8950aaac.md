## 0.1.2 (K3 fix rounds 2 and 3)

- No source change. `brick-proofs conform` now pins the layout of this crate (`model-crate-layout`):
  `src/lib.rs` is exactly `#![forbid(unsafe_code)] pub mod capabilities; pub mod models;`, the
  manifest has no `[lib]`, `[[bin]]`, `build` or non-path dependency, and `src/` holds only
  `lib.rs`, `capabilities.rs` and `models/`. Model files may not use macros (`macro_rules`, `$`).
- Round 3: `conform` reads this manifest header by header (tables allow-listed to `package`,
  `dependencies`, `dev-dependencies`, `lints`), refuses a `build.rs` at the crate root and requires
  `src` and `src/models` to be real directories.

