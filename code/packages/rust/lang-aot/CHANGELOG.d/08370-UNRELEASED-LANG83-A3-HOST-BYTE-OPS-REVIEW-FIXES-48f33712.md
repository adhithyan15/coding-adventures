## Unreleased — LANG83 A3 — host byte ops: review fixes

Static backends refuse a `host_write_byte` of unproven type (BEAM still traps at run time); host ops cannot be mixed with the old I/O builtins; the binary CIL entry points refuse the host ops as a typed `UnsupportedOps`. The host-op conformance runners have a 30 s watchdog and a VM instruction budget, print `SKIP` for a missing toolchain, and cover 64-bit end-of-input values and the WASM read import's range.

