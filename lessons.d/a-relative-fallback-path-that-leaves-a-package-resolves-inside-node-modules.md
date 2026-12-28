---
category: Native extensions & FFI
---

# A relative fallback path that leaves a package resolves inside node_modules once installed

`matrix-rust-napi` fell back to `src/../../../rust/matrix-rust-napi/` to find
its `.node` addon. In the monorepo that is the Rust crate; installed under
`node_modules/@coding-adventures/matrix-rust-napi/` it is
`node_modules/rust/matrix-rust-napi/`, which a package named `rust` controls
(CWE-427).

Load native code only from inside the package: have BUILD copy the artifact to
the package root and probe that one path. Test the candidate list with a fake
host and an installed `node_modules` module directory.
