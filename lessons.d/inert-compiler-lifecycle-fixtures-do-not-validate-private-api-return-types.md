---
category: Rust
---

# Inert compiler lifecycle fixtures do not validate private API return types

After resolving compiler-support metadata, the real isolated fixed driver build
found a type error: Rust1.100's catch_with_exit_code returns ExitCode, while the
initial entry point passed it to process::exit, which expects i32. Return that
ExitCode from main directly. Fake compiler/ELF fixtures test lifecycle and
binding rules but cannot establish that a private compiler API source compiles.
Read exact pinned signatures and require the real isolated build before
describing a trusted driver artifact as available.
