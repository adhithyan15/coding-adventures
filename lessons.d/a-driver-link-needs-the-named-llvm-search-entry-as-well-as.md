---
category: Rust
---

# A driver link needs the named LLVM search entry as well as its runtime bytes

After resolving split metadata and the unwind runtime, the real isolated
trusted driver link requested -lLLVM-23-rust-1.100.0-stable. Runtime discovery
had captured libLLVM.so.23.1-rust-1.100.0-stable, so those actual bytes alone
did not provide the linker's requested name. Add the fixed native search
directory and a reviewed tiny INPUT script referring only to that already
staged file. Reserve/count/hash the script and require its target before
assembly. Do not duplicate208MB of native runtime or resolve a host/candidate
path. Test both naming and resource limits, then require the real isolated
build; fake ELF results cannot validate native linkage dependencies.
