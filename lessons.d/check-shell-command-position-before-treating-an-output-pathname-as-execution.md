---
category: Testing & coverage
---

# Check shell command position before treating an output pathname as execution

The fixed driver-build test rejected the substring /out/fixed-driver followed
by a redirection. That is the compiler's -o output argument immediately before
the compiler stream redirection, not execution of the produced driver. Assert
the complete fixed compiler command and inspect command position rather than
using a substring that also matches an ordinary output pathname. Preserve the
separate invariant that no command runs the produced executable; the sandbox's
output filesystem remains noexec and the adapter passively inspects bytes.
