## [Unreleased]

### Changed — `BUILD`/`BUILD_windows` build and lint instead of echoing

Both recipes were an `echo` ("compile-only crate"), although the raw-dylib change
below means the crate links on Windows.  They now run `cargo build --release` and
`cargo clippy --all-targets -D warnings` on every OS.  The crate has no tests of its
own; its `napi_*` imports are exercised end to end by font-parser-node's smoke test,
which loads a real cdylib into Node.js.

### Fixed — addons now link on Windows

On `x86_64-pc-windows-msvc` every addon built on node-bridge failed to
link with `undefined symbol: napi_*` (42 of them for conduit): a PE/COFF
DLL must name the module behind each import, and nothing told the linker
that the N-API functions live in `node.exe`.  The `extern "C"` block is
now marked

```rust
#[cfg_attr(windows, link(name = "node.exe", kind = "raw-dylib", modifiers = "+verbatim"))]
```

so rustc writes the `node.exe` import table itself — the same imports
node-gyp's `node.lib` provides, with no download and no Node.js install
lookup.  Linux and macOS are unchanged (the attribute is Windows-only).
A cross-link of conduit for Windows went from 42 unresolved `napi_*`
symbols to none.  Limitation: the import is bound to a host executable
named `node.exe` (no delay-load hook for renamed hosts such as Electron).

