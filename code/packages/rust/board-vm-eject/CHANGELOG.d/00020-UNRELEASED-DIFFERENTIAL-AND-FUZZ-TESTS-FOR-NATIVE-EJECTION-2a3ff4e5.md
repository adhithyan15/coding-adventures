## Unreleased — Differential and fuzz tests for native ejection

- Add `tests/differential.rs`: seeded random programs, run on the real runtime and as ejected C, must produce the same hardware effects and result, including when a hook is made to fail. Ejected C is built with a strict warning set as errors and run under UBSan and AddressSanitizer. Mutated modules must never panic the ejector, and a refusal writes nothing. The tests need `cc` and fail without it.
- Fix: a GPIO read hook returning a HIGH other than `1` was passed through by `BOOL_TO_U32`, so the C returned (for example) 16 where the VM returned 1. The level is now normalised, and `bvm_native.h` states the read contract.
- Fix: emitted C had unused labels (`fault:` with no fallible hook call, and targets of jumps found only in unreachable code), which failed `-Werror` builds.
- Refuse C keywords as ejected function names (`InvalidFunctionName`).
