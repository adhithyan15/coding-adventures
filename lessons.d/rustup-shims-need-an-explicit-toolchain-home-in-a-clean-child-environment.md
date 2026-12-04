---
category: Supply chain & CI pinning
---

# Rustup shims need an explicit toolchain home in a clean child environment

A controller resolved the installed `rustc` shim and then launched Cargo in a
clean environment that omitted `RUSTUP_HOME`. The shim could not find the
already installed toolchain, even though the binary was present. A private
`CARGO_HOME` is correct for empty-cache Cargo resolution, but it is separate
from Rustup's pinned toolchain store.

Pin and validate `RUSTUP_HOME` as toolchain context, pass it explicitly to
Rustup proxy invocations, and keep it separate from the fresh private
`CARGO_HOME`. Preserve the proxy's command name (`rustc`, `cargo`) rather than
resolving both symlinks to the shared `rustup` executable.
