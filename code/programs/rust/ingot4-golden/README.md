# ingot4-golden

The Ingot-4 golden-program corpus (PF46 section 10.3, ING00 section 4.4; issue #20807, epic #20816).

```text
code/specs/data/ingot4/golden/
    G1.nib .. G7.nib, G5e.nib   human-readable Nib sources (copied from PF46 section 10.3);
                                NOT read by this program
    G1.hex .. G7.hex, G5e.hex   inputs: images produced by nib-compiler from the .nib files
    U1.asm                      input: hand-assembled carry cases (PF46 gives no Nib for U1)
    U1.hex                      generated: Intel HEX from the assembler
    <name>.expect.json          generated: final state, steps and flat hex image
```

Since LANG106 this program does not depend on `nib-compiler` (a frozen Route-A package; the
compiler-IR freeze gate forbids new dependents).  The fact "`nib-compiler` compiles each
committed `G*.nib` to exactly the image recorded in `G*.expect.json`" is verified by
`nib-compiler`'s own test suite (`tests/ingot4_golden.rs`); `check` keeps that image equal to
`G*.hex`, and the PF46 section 10.3 test pins both.  Here each Nib `<name>.hex` is a committed *input*:
it is decoded with `intel-4004-packager`, must start at origin 0, be non-empty, at most 4 KiB
and in canonical form (re-encoding reproduces the file byte for byte, so gaps, lower case,
CRLF and trailing junk are errors, never silently rewritten).

```sh
cargo run -- gen     # load the inputs, run the three models in lock step, write .expect.json (and U1.hex); never a Nib .hex
cargo run -- check   # vet the Nib .hex inputs; fail on any byte of drift in generated files; lock-step the three models; compare with the PF46 table
# both accept  --dir DIR  (trusted operator input: a path containing `..` is refused as a typo guard,
# but that does not confine writes; an absolute path or a symlinked directory is accepted as given)
```

`check` is what BUILD runs.  Each program runs through `cpu-lockstep` on **three** models:
`intel4004-simulator`, `intel4004-gatelevel` and the Ingot-4 netlist (`ingot4-oracles`, the HNL
simulation of `ingot4-netlist::build_top`), the netlist at W = 8 and again at W = 12, with one shared
step bound (10,000).  They must agree after every instruction, on the final PC, and the netlist must
report no undefined behaviour (PF46d section 10.2).  The
final state is compared with the table in `src/corpus.rs`: the recorded expectation from PF46
section 10.3 (measured 2026-12-07 on `intel4004-simulator`, which is oracle 1; it guards against
drift, it is not independent evidence of correctness).  U1 has no row in PF46, so its numbers were
measured here on the same oracles.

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

All three models agree on all nine, at both widths; the test `the_pf46_10_3_hex_images_match_the_generated_corpus`
reads the flat hex images of G1-G7 straight out of `code/specs/PF46-ingot-4-cpu.md` section 10.3
and requires the committed images' bytes to equal them.

## Wiring

A standalone cargo root with its own `Cargo.lock`, like `vos-model-sat` (there is no
programs-wide workspace); `cpu-lockstep` is a member of the packages workspace.

## OBSERVED behaviours

| Test | Pinned behaviour |
|---|---|
| `hostile_names.rs::observed_a_failed_rename_leaves_earlier_targets_new_and_removes_all_temporaries` | `gen` is atomic per file, not across files: if a rename fails part-way, earlier targets keep their new content, later ones their old content, and no temporary remains. |
| `hostile_check.rs::observed_an_empty_hex_image_is_a_bad_image` | An EOF-only `.hex` decodes to an empty image; it is `BadImage` (length 0), not a decode error. |
| `hostile_check.rs::hostile_hex_inputs_are_clean_errors`, `hostile_malformed_hex_files_are_errors_not_panics`, `hostile_assembler_input_for_u1_is_a_clean_error` | Damaged or hostile `.hex` text is a typed `BadHex`/`Drift`/`BadImage` error; the assembler *panics* for `SRC P200`, `FIN P130`, U+0149, U+0390 and `compile` catches it and returns `Compile`. |

## Known findings in other crates (follow-ups, not edited here)

* `intel-4004-assembler` **panics** on hostile text: `lib.rs` about line 194 (`2 * parse_pair`
  overflows `u8` for `SRC P200`, `FIN P130`) and about line 61 (slicing a line by its
  *upper-cased* length, which differs for U+0149 and U+0390).  `compile` catches both
  (`hostile_assembler_input_for_u1_is_a_clean_error`); the assembler should return an error.
* A caught panic still prints its message to stderr through the default panic hook.  That is
  harmless noise: nothing is leaked beyond the hostile input's own text, no state survives the
  unwind, and the exit status and the printed `error:` line are what callers should read.
* PF46 section 10.3 once said G5e differs from G5 at byte 8; the fixtures differ at the 4th byte
  (the `LDM` that loads `a`).  The spec is corrected, and the hex test now requires PF46 to name
  exactly the byte the fixtures differ at.

## Quality gates

| Gate | Status |
|---|---|
| G1 unit/branch coverage | met: line 98.85% (435 lines, 5 missed), branch 96.67% (60 branches, 2 missed), regions 98.10%; 53 tests (unit, integration, hostile, and the real binary). Same LLVM method as `cpu-lockstep` (`RUSTC_BOOTSTRAP=1 RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"`, `llvm-cov report --show-branch-summary --sources src`). The missed lines are the staging write/sync failure arms and the non-Linux branch of the open flags, which cannot be provoked from a test. |
| G2 hostile tests | met: `tests/hostile_check.rs` (malformed hex and JSON, hostile Nib and assembler sources), `tests/hostile_names.rs` (`..`, separators, symlinks, hard links, FIFOs, oversize, partial-rename) |
| G-sec weakness matrix | pending (see below; no row is "proved") |
| G3 integration | met: `tests/integration_gen_check.rs` (gen idempotent against committed files; real binary gen/check) |
| G4 lock-step | met: simulator, gate-level and netlist (W=8, W=12) agree on every program, every instruction |
| G5-G7 | pending / not applicable |
| `forbid(unsafe_code)`, narrow `required_capabilities.json` (fs read/list/write under the golden directory, env args, stdout), analyzer `--dir .` | met |
| clippy `--all-targets -D warnings`, rustfmt | met |
| Third-party dependencies | pending: `intel-4004-packager` transitively uses `hex` (not introduced here) |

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
| CWE-22 Path Traversal | discharged for file names; `--dir` is trusted | `hostile_names.rs::hostile_file_names_are_refused_everywhere`, `hostile_directory_arguments_with_dotdot_are_refused`, `hostile_symlinks_are_refused_for_read_and_write_and_the_target_is_untouched`, `binary_refuses_bad_usage_and_hostile_directories` | Name grammar has no separator and no `..`, so a *file name* cannot leave the directory.  `--dir` is **trusted operator input**: the `..` refusal is a typo guard and does **not** confine writes (an absolute path or a symlinked directory is accepted). Symlinks at a file are refused on read, replaced (not followed) on `gen`. `tested`. |
| CWE-79 Cross-Site Scripting (XSS) | not-applicable |  | No web output. |
| CWE-94 Code Injection / Eval | discharged | `hostile_check.rs::hostile_hex_inputs_are_clean_errors` (`$(rm -rf /)`), `hostile_assembler_input_for_u1_is_a_clean_error` | Inputs are only decoded or assembled, never executed on the host. `tested`. OBSERVED: `intel-4004-assembler` panics on some hostile text; caught and returned as `Compile` errors. The hex decoder is also wrapped in `catch_unwind`. |
| CWE-116 Improper Output Encoding | discharged | `hostile_check.rs::hostile_malformed_json_files_are_drift_not_panics` | `expect.json` is generated from numbers and a fixed name set. `tested`. |
| CWE-117 Log Injection | discharged | `hostile_names.rs::hostile_file_names_are_refused_everywhere` (NUL, spaces) | Error text carries only grammar-checked names (truncated to 64). `tested`. |
| CWE-400 Uncontrolled Resource Consumption | discharged | `hostile_check.rs::hostile_oversized_hex_is_refused_by_the_size_cap`, `hostile_non_utf8_and_oversized_sources_are_refused`, `hostile_names.rs::a_file_larger_than_the_cap_is_refused_after_at_most_cap_plus_one_bytes`, `a_fifo_named_like_a_corpus_file_is_refused_not_hung`, `store.rs::tests::a_reader_that_never_ends_is_refused_after_at_most_cap_plus_one_bytes` | 64 KiB read cap enforced by `take(cap + 1)` on the opened handle (not by trusting `metadata().len()`); FIFOs refused without blocking; step bound 10,000. `bounded`. |
| CWE-409 Decompression Bomb | discharged | `hostile_names.rs::hostile_oversized_file_on_disk_is_refused` | No decompressor; the cap bounds any "bomb" file. `bounded`. |
| CWE-674 Uncontrolled Recursion | discharged | `hostile_check.rs::hostile_sources_are_clean_compile_errors` (60,000 `(` in a `.hex`) | The program is iterative and the hex decoder is line-based. `tested`. |
| CWE-1333 Inefficient Regular Expression (ReDoS) | not-applicable |  | The program uses no regex. |
| CWE-407 Inefficient Algorithmic Complexity | discharged | `hostile_check.rs::hostile_hex_inputs_are_clean_errors` (60 KB line) | Inputs capped at 64 KiB, runs at 10,000 steps. `bounded`. |
| CWE-208 Observable Timing Discrepancy | not-applicable |  | No secrets. |
| CWE-330 Use of Insufficiently Random Values | not-applicable |  | No randomness. |
| CWE-327 Use of Broken or Risky Cryptographic Algorithm | not-applicable |  | No cryptography. |
| CWE-326 Inadequate Encryption Strength | not-applicable |  | No cryptography. |
| CWE-362 Concurrent Execution Race Condition | not-applicable |  | Single-threaded; analyzer: no `thread` capability. (Concurrent writers to the data directory are covered by row 367.) |
| CWE-367 Time-of-check Time-of-use (TOCTOU) Race Condition | reduced; not closed for a hostile writer in the directory | `hostile_names.rs::hostile_symlinks_are_refused_for_read_and_write_and_the_target_is_untouched`, `a_fifo_named_like_a_corpus_file_is_refused_not_hung`, `store.rs::tests::the_open_itself_refuses_to_follow_a_symlink` | Reads: one `open` (on Linux with `O_NOFOLLOW \| O_NONBLOCK`, literal per-arch constants, no `unsafe`), then `metadata().is_file()` on the handle, so the pre-check and the open cannot be split by a swap.  Writes never open the target: they `rename` a `create_new` temporary over it, which replaces whatever entry is there.  Not guaranteed: `rename` is atomic per file but **not across files** (an I/O failure part-way leaves earlier targets new; `observed_a_failed_rename_leaves_earlier_targets_new_and_removes_all_temporaries`); on non-Linux targets the read relies on the `symlink_metadata` pre-check alone; a process that can already write the data directory can still add or swap entries. `tested`. |
| CWE-502 Deserialization of Untrusted Data | discharged | `hostile_check.rs::hostile_malformed_hex_files_are_drift_not_panics`, `hostile_malformed_json_files_are_drift_not_panics` | Committed files are compared as bytes, never parsed by `check`. `tested`. |
| CWE-1321 Prototype Pollution | not-applicable |  | Rust; no dynamic object model. |
| CWE-20 Improper Input Validation | discharged | `hostile_check.rs`, `hostile_names.rs`, `integration_gen_check.rs::binary_refuses_bad_usage_and_hostile_directories` | Every input is validated and ends in a `GoldenError`. `tested`. |
| CWE-843 Access of Resource Using Incompatible Type (Type Confusion) | not-applicable |  | No type-erased or reinterpreted data. |
| CWE-704 Incorrect Type Conversion or Cast | excluded | `hostile_check.rs::hostile_non_utf8_and_oversized_sources_are_refused` | Bytes to `String` via `from_utf8`; sizes via `try_from`. `tested`. |
