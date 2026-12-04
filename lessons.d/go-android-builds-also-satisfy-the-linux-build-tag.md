---
category: Cross-platform & Windows BUILD_windows
---

# Go Android builds also satisfy the linux build tag

The inactive site-input carrier primitive was qualified only for Linux/amd64,
but `linux && amd64` also selected it for Android/amd64. Independent exact-head
review caught the unintended I/O-capable surface using Go 1.26.1 `go list`.

If Android is unqualified, use `linux && amd64 && !android` for the adapter
and `!linux || !amd64 || android` for its explicit pre-I/O refusal. Apply the
same constraints to the paired tests. Verify selected source and test files
with GOOS/GOARCH-specific `go list`; compiling the intended Linux target alone
does not establish the exclusion. Other implied platform tags need the same
care whenever a security or capability boundary depends on the operating system.
