---
category: BUILD files & dependency management
---

# Verify the compiler identity when a short command name belongs to another program

While preparing Go build-input tests, shutil.which found /usr/bin/go. Running
go version returned "Go: Unknown option: version" rather than a Go toolchain
version, so that short executable name did not establish a usable compiler.
No Go compilation or test result was claimed from this failed identity probe.

Resolve the executable and inspect its actual identity/version before using it
as a language SDK. Check known existing toolchain locations or the selected
environment's capability guidance; do not replace a shared unrelated executable
or treat an unrelated program's failure as a source/build regression. Keep any
unavailable toolchain explicitly unexercised until a real compiler is selected.
