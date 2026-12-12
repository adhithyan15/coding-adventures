### [Added] Offline native linker selftest

- Snapshot a closed caller-trusted GCC14.2/BFD driver, startup and runtime subset alongside Rust1.100, and link only a fixed harmless fixture inside the constrained offline root. Explicit fixed linker selection, bounds and owned-resource teardown remain mandatory.
- Require passive ELF admission for the positive result and a specific missing-object linker refusal. No produced executable is run; candidate objects, authenticated tools/build receipts, installed validation and full capability/evidence/approval binding remain separate requirements. No F13 pass.
