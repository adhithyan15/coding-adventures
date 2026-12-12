---
category: CI & GitHub Actions
---

# A hermetic child environment must still pass the variables the toolchain needs to discover the platform SDK (Windows MSVC LIB)

The board-vm-client RESET controls compile ran in an allowlisted child
environment that stripped ProgramFiles, ProgramFiles(x86), ProgramData and
SystemDrive. On a Windows runner without vcvars (LIB unset) rustc could not
run its MSVC discovery, so rust-lld failed with "could not open
'kernel32.lib'". The fix forwards only those validated location variables
when LIB is unset. When hardening an environment, test the allowlist on every
CI OS lane, and keep the discovery variables of each platform toolchain in it.
