# Weakness matrix: barcode-decode-1d (Rust lane)

One row per class of `code/specs/data/weakness-registry-v2.json`
(`tests/weakness_matrix.rs` keeps it complete). This is a reviewed argument with
tests, **not** the mechanical VER15 assurance report: *discharged* here means
attack tests, a fuzzer aimed at the class and an argument. None of these rows
reaches the registry's formal proof floor.

| CWE | Status | Evidence |
| --- | --- | --- |
| 416 | excluded | Safe Rust: `#![forbid(unsafe_code)]`, `no_std`, no dependencies, no FFI. |
| 787 | excluded | Safe Rust: `#![forbid(unsafe_code)]`, `no_std`, no dependencies, no FFI. |
| 125 | excluded | Safe Rust: `#![forbid(unsafe_code)]`, `no_std`, no dependencies, no FFI. |
| 415 | excluded | Safe Rust: `#![forbid(unsafe_code)]`, `no_std`, no dependencies, no FFI. |
| 476 | excluded | Safe Rust: `#![forbid(unsafe_code)]`, `no_std`, no dependencies, no FFI. No raw pointers. |
| 190 | discharged | Sizes are bounded before any multiplication (`validate_image`), and a line has at most 8,192 x 256 sub-pixel units. `every_limit_is_exact`, `hostile_dimensions_and_stride`, run-list fuzz `hostile.rs` (debug, overflow checks on). |
| 78 | excluded | Declares no capability; the capability analyzer (run by BUILD) verifies it. |
| 89 | excluded | Declares no capability; the capability analyzer (run by BUILD) verifies it. |
| 22 | excluded | Declares no capability; the capability analyzer (run by BUILD) verifies it. |
| 79 | excluded | Declares no capability; the capability analyzer (run by BUILD) verifies it. |
| 94 | excluded | Compiled language, no evaluation of input. Declares no capability; the capability analyzer (run by BUILD) verifies it. |
| 116 | excluded | Returns typed values, serialises nothing. Callers must escape `text`: Code 128 can carry control characters. |
| 117 | excluded | Writes no logs; errors carry no input data. Declares no capability; the capability analyzer (run by BUILD) verifies it. |
| 400 | discharged | Dimension, stride, scanline, character, sighting, group and result caps plus `MAX_STEPS`; work before each step is constant. `worst_case_frames_finish` (64 scanlines, largest frames), allocation budget in `arbitrary_bytes_never_panic`. |
| 409 | excluded | Input is raw pixels; nothing is decompressed. |
| 674 | excluded | No recursive functions (by review). |
| 1333 | excluded | No regular expressions (no dependencies). |
| 407 | discharged | All searches are over fixed tables or capped lists; sliding minima are linear (`sliding_matches_brute_force`). Run lists repeated to absurd lengths in `damaged_symbols_as_run_lists`. |
| 208 | excluded | No secret operands. |
| 330 | excluded | No randomness. |
| 327 | excluded | No cryptography. |
| 326 | excluded | No cryptography. |
| 362 | excluded | No threads or shared mutable state; the pixel borrow is immutable. |
| 367 | excluded | No external state; a shared borrow cannot change between validation and use. |
| 502 | excluded | Creates no objects chosen by the input; output is one fixed struct. |
| 1321 | excluded | No prototype chain. |
| 20 | discharged | Every size and option is checked first (`every_limit_is_exact`, `tests/fuzz.rs`). A symbol needs quiet zones, checksum where mandatory, and agreement between scanlines that share no pixels (`thin_pictures_cannot_agree_with_themselves`, fault matrix). |
| 843 | excluded | Statically typed; no `unsafe`, `Any` or transmute. |
| 704 | discharged | Numeric `as` casts are all on values bounded by the limits above or by table length; fallible conversions use `try_from`. `hostile.rs` and the pixel fuzzer. |

Also checked, outside the registry:

| Class | Status | Evidence |
| --- | --- | --- |
| CWE-129 | discharged | Indices are derived from validated sizes or checked with `get`. Run-list fuzz and pixel fuzz. |
| CWE-617 | discharged | No `unwrap`, `expect`, `panic!` or `assert!` outside tests. Fuzzers treat any panic as failure (CWE-248 likewise). |
| CWE-770 | discharged | Same caps as CWE-400; `over_long_symbols_are_refused`. |
| CWE-835 | discharged | Every loop advances an index; `hostile.rs` asserts each hit ends past its start. |
| CWE-1284 | discharged | Quantities (width, height, stride, scanlines, digit counts) are range-checked at exact limits. |

## Gaps

- No formal proof of any row (E5 **not-yet-provable**). Plan: a Warrant module
  with `steps` bounds.
- No VER01 assurance report.
- Fuzzing is seeded and mutation-based, not coverage-guided.
- A wrong read is made unlikely, not impossible: ITF, Code 39 and Codabar have
  no mandatory checksum (see README, "Known limit: ITF"). Code 128, EAN and
  UPC have one, but damage across every scanline can still get past it.
- CPU time is bounded by the caps but not measured by a test.
- A crafted picture can fill the sighting or group caps and hide a real symbol
  (a missed read); this can also hide the longer ITF read that would have
  discredited a truncated one.
