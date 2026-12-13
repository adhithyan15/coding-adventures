---
category: Supply chain & CI pinning
---

# Install auxiliary LLVM tools separately from an admitted compiler sysroot

Adding rustup's matching llvm-tools component put a versioned LLVM shared
library into the previously admitted target sysroot lib directory. The strict
compiler file-layout receiver correctly refused it before container execution;
there was no compiler frame to inspect. Trace the fixed inner admission error
before assuming a source/compiler or frame-budget failure.

Retain the two required LLVM executables and their component libraries in a
separate tool root, then remove the newly installed component to restore the
original compiler layout. Keep the compiler admission policy unchanged. New
auxiliary tools need their own exact byte/dependency/context admission rather
than silently changing a previously qualified tool set.
