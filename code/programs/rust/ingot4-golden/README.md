# ingot4-golden

The Ingot-4 golden-program corpus (PF46 section 10.3, ING00 section 4.4; issue #20807, epic #20816).

```text
code/specs/data/ingot4/golden/
    G1.nib .. G7.nib, G5e.nib   inputs: Nib sources copied from PF46 section 10.3
    U1.asm                      input: hand-assembled carry cases (PF46 gives no Nib for U1)
    <name>.hex                  generated: Intel HEX from the compiler
    <name>.expect.json          generated: final state, steps and flat hex image
```

```sh
cargo run -- gen     # compile, run both oracles, write .hex and .expect.json
cargo run -- check   # recompile; fail on any byte of drift; lock-step both oracles; compare with the PF46 table
# both accept  --dir DIR  (a path containing `..` is refused)
```

`check` is what BUILD runs.  Each program runs through `cpu-lockstep` on
`intel4004-simulator` and `intel4004-gatelevel` with one shared step bound (10,000), and the
final state is compared with the independent table in `src/corpus.rs`.

| Program | Bytes | Steps | Final registers (ACC=0, CY=0, halted) |
|---|---|---|---|
| G1 | 12 | 11 | R2=5 R3=7 R4=12 |
| G2 | 32 | 31 | R2..R9 = 0 1 1 2 3 5 8 13 |
| G3 | 18 | 15 | R1=6 R2=6 |
| G4 | 8 | 5 | R2=1 R3=11 |
| G5 (a=3) | 26 | 21 | R2=3 R3=9 R4=1 R5=3 |
| G5e (a=4) | 26 | 20 | R2=4 R3=1 R4=0 R5=3 |
| G6 | 41 | 101 | R1=12 R2=12 R3=12 R4=4 R5=4 |
| G7 | 37 | 180 | R1=1 R2=13 R3=5 R4=7 R5=7 |
| U1 | 15 | 15 | R2=9 R3=2 R4=1 R5=1 |

Both oracles agree on all nine; every byte image equals the flat hex printed in PF46.

## Wiring

A standalone cargo root with its own `Cargo.lock`, like `vos-model-sat` (there is no
programs-wide workspace); `cpu-lockstep` is a member of the packages workspace.

## OBSERVED behaviours

| Test | Pinned behaviour |
|---|---|
| `hostile_check.rs::observed_an_empty_nib_source_compiles_to_a_one_byte_image` | `nib-compiler` accepts an empty source (1-byte image); the table rejects it. |
| `hostile_check.rs::hostile_sources_are_clean_compile_errors` | `nib-compiler` *panics* on a lexically invalid source (`$`, NUL, quotes); `compile` catches it and returns `Compile`. A 60 KB identifier compiles; 60,000 `(` is a clean error. |

## Quality gates

| Gate | Status |
|---|---|
| G1 unit/branch coverage | pending for the program (the 95% gate is measured on `cpu-lockstep`; the program is exercised by 32 tests including the real binary) |
| G2 hostile tests | met: `tests/hostile_check.rs` (malformed hex and JSON, hostile sources), `tests/hostile_names.rs` (`..`, separators, symlinks, oversize) |
| G-sec weakness matrix | pending (see below; no row is "proved") |
| G3 integration | met: `tests/integration_gen_check.rs` (gen idempotent against committed files; real binary gen/check) |
| G4 lock-step | met: both oracles agree on every program |
| G5-G7 | pending / not applicable |
| `forbid(unsafe_code)`, narrow `required_capabilities.json` (fs read/list/write under the golden directory, env args, stdout), analyzer `--dir .` | met |
| clippy `--all-targets -D warnings`, rustfmt | met |
| Third-party dependencies | pending: `nib-compiler` transitively uses `regex`, `hex` (not introduced here) |

### Weakness matrix

| Class | Status | Attack test | What closes it |
|---|---|---|---|
| CWE-416 Use After Free | excluded | `hostile_check.rs::hostile_malformed_hex_files_are_drift_not_panics` | `forbid(unsafe_code)`; analyzer. `tested`. |
| CWE-787 Out-of-bounds Write | excluded | `hostile_check.rs::hostile_oversized_hex_is_refused_by_the_size_cap` | `forbid(unsafe_code)`; reads capped at 64 KiB. `tested`. |
| CWE-125 Out-of-bounds Read | excluded | `hostile_check.rs::hostile_malformed_json_files_are_drift_not_panics` | `forbid(unsafe_code)`. `tested`. |
| CWE-415 Double Free | excluded | `hostile_check.rs::hostile_malformed_hex_files_are_drift_not_panics` | `forbid(unsafe_code)`. `tested`. |
| CWE-476 NULL Pointer Dereference | excluded | `hostile_check.rs::hostile_missing_files_are_reported` | Missing files are `Option`/`Err`, never null. `tested`. |
| CWE-190 Integer Overflow to Buffer Boundary | pending | `hostile_check.rs::hostile_oversized_hex_is_refused_by_the_size_cap` | Sizes via `u64` -> `usize::try_from`; overflow-freedom proof pending (W1/W2). |
| CWE-78 OS Command Injection | discharged | `hostile_names.rs::hostile_file_names_are_refused_everywhere` (`G1.hex; rm -rf /`) | No process is spawned (the analyzer only reports `ExitCode`); names are `[A-Za-z0-9_.]`. `tested`. |
| CWE-89 SQL Injection | not-applicable |  | No database. |
| CWE-22 Path Traversal | discharged | `hostile_names.rs::hostile_file_names_are_refused_everywhere`, `hostile_directory_arguments_with_dotdot_are_refused`, `hostile_symlinks_are_refused_for_read_and_write_and_the_target_is_untouched`, `binary_refuses_bad_usage_and_hostile_directories` | Name grammar has no separator and no `..`; `--dir` with `..` refused; symlinks refused. `tested`. |
| CWE-79 Cross-Site Scripting (XSS) | not-applicable |  | No web output. |
| CWE-94 Code Injection / Eval | discharged | `hostile_check.rs::hostile_sources_are_clean_compile_errors` (`$(rm -rf /)`, `eval`) | Sources are only compiled, never executed on the host. `tested`. OBSERVED: `nib-compiler` panics on invalid lexemes; caught. |
| CWE-116 Improper Output Encoding | discharged | `hostile_check.rs::hostile_malformed_json_files_are_drift_not_panics` | `expect.json` is generated from numbers and a fixed name set. `tested`. |
| CWE-117 Log Injection | discharged | `hostile_names.rs::hostile_file_names_are_refused_everywhere` (NUL, spaces) | Error text carries only grammar-checked names (truncated to 64). `tested`. |
| CWE-400 Uncontrolled Resource Consumption | discharged | `hostile_check.rs::hostile_oversized_hex_is_refused_by_the_size_cap`, `hostile_non_utf8_and_oversized_sources_are_refused`, `hostile_names.rs::hostile_oversized_file_on_disk_is_refused_before_reading` | 64 KiB read cap; step bound 10,000. `bounded`. |
| CWE-409 Decompression Bomb | discharged | `hostile_names.rs::hostile_oversized_file_on_disk_is_refused_before_reading` | No decompressor; the cap bounds any "bomb" file. `bounded`. |
| CWE-674 Uncontrolled Recursion | discharged | `hostile_check.rs::hostile_sources_are_clean_compile_errors` (60,000 nested `(`) | The program is iterative; the parser it calls survives the 64 KiB-capped probe. `tested`; recursion depth inside `nib-compiler` is not proved. |
| CWE-1333 Inefficient Regular Expression (ReDoS) | not-applicable |  | The program uses no regex (`nib-compiler` depends on `regex`, which is linear-time). |
| CWE-407 Inefficient Algorithmic Complexity | discharged | `hostile_check.rs::hostile_sources_are_clean_compile_errors` (60 KB identifier) | Inputs capped at 64 KiB, runs at 10,000 steps. `bounded`. |
| CWE-208 Observable Timing Discrepancy | not-applicable |  | No secrets. |
| CWE-330 Use of Insufficiently Random Values | not-applicable |  | No randomness. |
| CWE-327 Use of Broken or Risky Cryptographic Algorithm | not-applicable |  | No cryptography. |
| CWE-326 Inadequate Encryption Strength | not-applicable |  | No cryptography. |
| CWE-362 Concurrent Execution Race Condition | not-applicable |  | Single-threaded; analyzer: no `thread` capability. (Concurrent writers to the data directory are covered by row 367.) |
| CWE-367 Time-of-check Time-of-use (TOCTOU) Race Condition | pending | `hostile_names.rs::hostile_symlinks_are_refused_for_read_and_write_and_the_target_is_untouched` | The symlink check precedes the write and is not atomic with it; a racing process inside the data directory could win. Closed by openat/O_NOFOLLOW (needs `unsafe` or a libc dependency) or a Warrant proof. |
| CWE-502 Deserialization of Untrusted Data | discharged | `hostile_check.rs::hostile_malformed_hex_files_are_drift_not_panics`, `hostile_malformed_json_files_are_drift_not_panics` | Committed files are compared as bytes, never parsed by `check`. `tested`. |
| CWE-1321 Prototype Pollution | not-applicable |  | Rust; no dynamic object model. |
| CWE-20 Improper Input Validation | discharged | `hostile_check.rs`, `hostile_names.rs`, `integration_gen_check.rs::binary_refuses_bad_usage_and_hostile_directories` | Every input is validated and ends in a `GoldenError`. `tested`. |
| CWE-843 Access of Resource Using Incompatible Type (Type Confusion) | not-applicable |  | No type-erased or reinterpreted data. |
| CWE-704 Incorrect Type Conversion or Cast | excluded | `hostile_check.rs::hostile_non_utf8_and_oversized_sources_are_refused` | Bytes to `String` via `from_utf8`; sizes via `try_from`. `tested`. |
