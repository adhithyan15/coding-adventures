---
category: Cross-platform & Windows BUILD_windows
---

# Windows API output pointers must stay pointer-typed between syscalls

A Windows CI `go vet` pass found unsafe-pointer warnings where C API output
addresses were stored as `uintptr` and converted back before dereferencing.
Keep returned addresses as `unsafe.Pointer` from the syscall output slot through
all reads. Convert only while building the integer arguments required by
`syscall.Proc.Call`; convert a descriptor to `syscall.Handle` only at its
`LocalFree` call. For variable-length records returned by C APIs, validate the
entire nested record span against its containing record before calling a parser
that reads it. Cross-target vet and test compilation catch static ABI mistakes,
but do not demonstrate that the Windows API accepts the runtime ACL or handle.
