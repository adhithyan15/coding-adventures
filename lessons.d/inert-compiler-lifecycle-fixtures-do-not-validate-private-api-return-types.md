---
category: Rust
---

# Inert compiler lifecycle fixtures do not validate private API return types

The SourceMap extension also failed its first actual pinned build: the
RelativeBytePos.to_u32 method is supplied by rustc_span::Pos, not an inherent
method. Python lifecycle fixtures passed because they never compile Rust.
Import the exact pinned extension trait, then rebuild and rerun all actual
premises. A method appearing in upstream calls does not establish that its
trait is already in this driver's scope.

After resolving compiler-support metadata, the real isolated fixed driver build
found a type error: Rust1.100's catch_with_exit_code returns ExitCode, while the
initial entry point passed it to process::exit, which expects i32. Return that
ExitCode from main directly. Fake compiler/ELF fixtures test lifecycle and
binding rules but cannot establish that a private compiler API source compiles.
Read exact pinned signatures and require the real isolated build before
describing a trusted driver artifact as available.
