---
category: Repo policy / workflow reminders
---

# Compare binary closure against a pre-change baseline, not a regression-bearing parent

When checking whether a change preserves a production binary's dependency and
ELF closure, compare with the last known-good baseline from before the change.
A current parent can already contain the regression under review. Build both
production binaries with the same toolchain and flags, then compare production
package dependencies and ELF interpreter/needed entries. A test binary or a
CGO-disabled build does not stand in for the default production binary.

In the Kiln N2 work, comparing with the post-N2 parent made its new
`os/user`-induced `runtime/cgo` dependency look expected. The original baseline
had neither dependency, so the fix removed `os/user` without adding a cgo
shim.
