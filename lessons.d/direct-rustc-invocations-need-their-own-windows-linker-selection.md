---
category: Rust
---

# Direct rustc invocations need their own Windows linker selection

The trig fixture generator cross-checks its reference implementation by invoking
`rustc` directly. On Windows, the selected compiler inherited the runner's
`link.exe` from Git for Windows, which is GNU coreutils rather than an MSVC
linker. Cargo's target linker setting did not help because this command never
went through Cargo.

For the exact x64 MSVC host, query the already-selected `rustc` for its host
tuple and sysroot, then pass that toolchain's absolute bundled `rust-lld.exe` as
the linker for this invocation. Fail clearly if the query or bundled linker is
unavailable; do not fall back to an ambient `link.exe` or rewrite `PATH`. Leave
other hosts and the separate C compiler invocation unchanged. When a build
script calls a compiler directly, configure that compiler call explicitly
instead of assuming package-manager linker settings apply.
