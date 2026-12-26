# cpu-lockstep

An N-way **lock-step differential harness** for 4-bit CPU models: run several
independent implementations of one CPU on the same program bytes, one instruction
at a time, and stop at the first instruction after which they disagree.  This is
the harness of PF46 section 10.1 (issue #20807, part of the Ingot epic #20816).

```text
                 program bytes (1 to 4096)
        +-----------+-----------+-----------+
        v           v           v           v
   intel4004-    intel4004-   (Ingot-4     any other
   simulator     gatelevel     netlist,    `Oracle`
   (adapter)     (adapter)     #20797)
        |           |           |           |
        +-- one normalised TraceRow per retired instruction --+
                                |
                          compare, field by field
                                |
              Agree(Run)  or  Diverged(step, who, which fields, last 5 rows)
```

It is a *kit* crate: pure, `#![forbid(unsafe_code)]`, no file, process, clock or
environment access.  Program bytes and the step bound are injected by the caller.

## Where it fits

`nib-compiler` makes the golden bytes (committed under `code/specs/data/ingot4/golden/`; this crate does not depend on the compiler, see LANG106); `ingot4-golden` (a program, `code/programs/rust/ingot4-golden`)
feeds the golden programs to this harness; the two 4004 oracles and, later, the
Ingot-4 netlist are the oracles.  The harness never edits an oracle: a mismatch is
a bug in the thing that disagrees, and the fix lands there.

## Usage

```rust
use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{run_lockstep, Verdict};

// LDM 5; XCH R2; HLT
let program = [0xD5, 0xB2, 0x01];
let mut sim = SimulatorOracle::new();
let mut gate = GateLevelOracle::new();
// The step bound is a required argument: there is no unbounded variant.
match run_lockstep(&mut [&mut sim, &mut gate], &program, 1_000).unwrap() {
    Verdict::Agree(run) => assert_eq!(run.final_state.regs[2], 5),
    Verdict::Diverged(d) => panic!("{d}"), // step, oracles, field diff, last 5 rows
}
```

## Design

| Piece | Module | Notes |
|---|---|---|
| `Oracle` trait | `oracle` | `name`, `reset`, `load`, `step`, `state`, and the optional `ext_state` and `ext_claims`. Five required methods, so a netlist adapter fits without any change to the core. |
| Extended state | `ext` | `ExtState`: what the PF46 tuple lacks, compared between voting oracles only (below). |
| Trace normaliser | `state` | `normalise` folds an oracle's report into PF46's tuple `(pc_before, mnemonic, acc, carry, r0..r15, stack_ptr, stack_slots, halted)`. |
| Runner | `runner` | `run_lockstep`; `Verdict`, `Divergence` (step, disagreeing oracles, `FieldDiff`s, ring-buffer history of the last 5 rows per oracle). |
| Gate-mutation hook | `mutation` | `GateMutable` + `mutation_sweep`: the interface the Ingot-4 netlist adapter (#20797) implements to ask "would the harness notice a stuck gate?". No netlist knowledge lives here. The sweep first runs the *healthy* design (a wrong healthy design is `BaselineDiverged`, never "100% killed"), checks after `set_mutation(Some(i))` + `reset()` that `active_mutation()` is still `Some(i)` (`MutationLostOnReset` otherwise), and refuses more than `MAX_MUTANTS` mutants. |
| Adapters | `adapters` | `SimulatorOracle`, `GateLevelOracle`. |

### Cargo features (why the adapters are optional)

The core has **no dependencies**.  The adapters pull in the whole 4004 stack
(`intel4004-gatelevel` brings `logic-gates` and `arithmetic`), so they sit behind
features: `simulator` (the behavioural oracle) and `gatelevel` (implies
`simulator`).  Both are on by default so a plain `cargo test` covers them; a
consumer that only wants the harness uses `default-features = false`, and the future
netlist adapter lives in the chip crate and never pays for oracles it does not use.

A third feature, `fault-injection`, is **not** on by default: it exposes
`SimulatorOracle::simulator_mut`, which lets a sabotage control rewrite the
simulator between steps. Only this crate's tests enable it (a self
dev-dependency, so a plain `cargo test` still runs them; it adds no crate).

### The normaliser, exactly

* `mnemonic` is the opcode word only: first whitespace token, ASCII upper-cased,
  non-alphanumerics dropped, at most 8 characters.  (`JCN 0x4,0x0E` and `JCN 4,0E`
  both become `JCN`; operand *effects* are compared through registers, stack and PC.)
* Values are never masked, so an `acc` of `0x1F` stays visible.
* PF46's tuple holds `pc_before` only; the runner also compares the final PC once
  at termination, so a machine that ends at a different PC is reported.
* One `max_steps` for every oracle, by construction (PF46: a mismatched bound once
  produced a false divergence).

### Extended state: RAM, ports, bank, `SRC`

The PF46 tuple has no RAM, so a machine with an aliased RAM decoder agrees on it
until a program reads the damage back. `Oracle::ext_state` reports the rest
(ING04 slice C2), and the runner compares it after every instruction.

| Field | State | `SimulatorOracle` | `GateLevelOracle` | default (e.g. a netlist without RAM) |
|---|---|---|---|---|
| `ram` | 64-bit digest of the 256 main characters | votes | votes | does not vote |
| `status` | 64-bit digest of the 64 status characters | votes | votes | does not vote |
| `outputs` | the four RAM output ports (`WMP`) | votes | votes | does not vote |
| `rom_port` | the ROM port latch (`WRR`) | votes | votes | does not vote |
| `dcl` | the **2-bit** RAM bank | votes | votes | does not vote |
| `src` | latched register and character | votes | votes | does not vote |

* "Does not vote" is `None`. Such a field is never compared, neither with another
  oracle nor with a default. A field needs two voters to be compared at all;
  `Run::ext_compared` counts, per field, the rows at which that happened, so 0
  means the run says nothing about it.
* `DCL`'s third bit and `SRC`'s chip-select bits `[7:6]` are modelled by neither
  4004 oracle, so no field holds them.
* A wrapper oracle must forward `ext_state` or it stops voting.

#### An agreement is not coverage

**A lock-step agreement says nothing about an extended field unless
`Run::require_ext_compared` passed for it.**  A run whose counters are all 0 is
still `Verdict::Agree`.  Name what you rely on:

```rust,ignore
let run = run_lockstep(&mut [&mut sim, &mut gate], &program, 1_000)?.into_agreement()?;
// Every field, at every row (the power-on row included).
run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)?;
```

A short field is `LockstepError::ExtNotCompared { required, fields }`, which
names each one with the number of comparisons it got (a `min` of 0 counts as 1).

`Oracle::ext_claims` lets an adapter declare what it votes on (both 4004
adapters claim all six). `mutation_sweep` requires every field claimed by
**both** of its oracles to have been compared at every row of the healthy
baseline. A wrapper that forwards neither method claims nothing, so only the
caller's explicit `require_ext_compared` catches that.

### The `Oracle` contract an adapter must honour

* An adapter derives the mnemonic it reports from **its own fetched byte**, never from the
  reference oracle or the input image; otherwise the `mnemonic` field agrees by construction.
* For `GateMutable`, `reset()` must **keep** the active mutation.  This is detected: after
  `set_mutation(Some(i))` and `reset()` the sweep asks `active_mutation()` and refuses with
  `MutationLostOnReset { index: i }` unless it is `Some(i)` (tests
  `a_mutable_oracle_whose_reset_clears_the_mutation_is_detected`).  What cannot be detected is
  an adapter whose `active_mutation()` lies; the baseline run and the survivor list are the
  remaining defence.
* The sweep runs the healthy design first.  If it already disagrees with the reference it
  returns `BaselineDiverged { step }` and runs no mutant (test
  `a_healthy_but_wrong_mutable_oracle_is_refused_with_baseline_diverged`).

### Bounds

`MAX_PROGRAM_BYTES = 4096`, `MAX_STEP_BOUND = 1_000_000`, `MAX_ORACLES = 8`,
`HISTORY_DEPTH = 5`, `MAX_MUTANTS = 100_000` (a 1,500-cell netlist with stuck-at-0/1 per cell is about
3,000 mutants), and `MAX_SWEEP_STEPS = 100_000_000` for a whole mutation sweep:
`(mutants + 1) * max_steps`, baseline included (a full Ingot-4 sweep is about 3 * 10^7).
Past a bound the run is refused with a typed `LockstepError` before any oracle executes.

## OBSERVED behaviours (pinned by tests, so a change is a visible decision)

The Rust test names start `observed_`; they stand for the `OBSERVED:` tests of ING00 section 9.5.

| Test | What it pins |
|---|---|
| `adapters.rs::observed_four_deep_call_overwrites_the_oldest_return_address` | A fourth nested `JMS` silently overwrites the oldest return address, identically on both oracles (PF46 section 5). |
| `adapters.rs::observed_pc_after_hlt_is_one_past_the_hlt_byte` | Both oracles leave PC one past the `HLT` byte; PF46 row 14 says "PC frozen". A netlist that freezes the PC *at* `HLT` is reported by the final-PC comparison. |
| `adapters.rs::observed_oracles_reject_tier_d_bytes_that_the_netlist_treats_as_nop` | Both oracles refuse bytes `0x02..=0x0F`, `0xFE`, `0xFF`; PF46 section 4.3 says Ingot-4 decodes them as `NOP`. Reported as a clean harness error. |
| `hostile_input.rs::observed_4_kib_of_nops_diverges_at_the_pc_wrap` | **The two oracles disagree** when the PC runs off a full 4 KiB ROM: the simulator refuses the fetch, the gate-level model wraps to 0 (12-bit PC). Reported as a divergence at step 4097. |
| `hostile_oracles.rs::observed_a_panicking_oracle_panics_the_run` | The runner does not catch a panic raised inside an oracle; oracles are trusted code. |

## Quality gates

Status vocabulary follows ING00 section 9.4: *met* with the number or command, or
*pending*.  Nothing here is called "proved" unless a proof exists; passing tests
reach the rung `tested`, or `bounded` where a stated limit is hit.

| Gate | Status |
|---|---|
| G1 unit tests, line and branch >= 95% | met: line 98.64% (734 lines, 10 missed), branch 98.81% (84 branches, 1 missed), regions 97.26%; 88 tests including doc tests. Measured at 0.2.0 with the llvm-cov method of `gate-netlist-format/README.md` (`RUSTC_BOOTSTRAP=1 RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"`, `llvm-profdata merge`, `llvm-cov report --show-branch-summary --sources src` over the test binaries). |
| G2 hostile and fuzz tests | met: `tests/hostile_input.rs`, `hostile_oracles.rs`, `hostile_fuzz.rs` (seeded xorshift, 100 ISA programs + 120 arbitrary-byte programs through both real oracles). No VER05/VER06 engine is wired for Rust yet; property tests of algebraic laws: pending. |
| G-sec weakness matrix | pending: every row below names an attack test and none is "proved"; the assurance report needs a Warrant document (W-track) |
| G3 integration | met: `tests/integration_golden.rs` (committed golden images -> both oracles through this harness -> PF46 final state, G1-G7 and G5e; that the images are what `nib-compiler` emits is checked in `nib-compiler/tests/ingot4_golden.rs`) |
| G4 differential / lock-step | met for the two oracles (simulator vs gate-level: every golden program agrees, see `ingot4-golden`); the Ingot-4 netlist as third oracle: pending #20797; Verilator/Yosys: pending |
| G5 exhaustive | pending (not applicable to the harness itself; the exhaustive checks live in the chip crates) |
| G6 SAT/DRAT with sabotage controls | not applicable to this crate; the *mutation control* is `tests/mutation_control.rs` (a faulty mock oracle, divergence reported at the first affected instruction) |
| G7 Warrant contract | pending |
| `#![forbid(unsafe_code)]` | met |
| `required_capabilities.json` empty | met |
| Capability analyzer `--dir .`, `--check-module`, `--verify-cert effect_certificate.json` (BUILD and BUILD_windows) | met: `PASS ... capability check succeeded`, `unsafe_code=absent inline_assembly=absent foreign_linkage=absent ffi=absent`; 2 unanalyzed dependencies (the two oracle crates, optional) |
| clippy `--all-targets -D warnings`, rustfmt, `cargo doc -D warnings` | met |
| Zero third-party runtime dependencies (VER31 F8) | met for this crate (in-repo path dependencies only; the one dev-dependency is the crate itself) |
| Miri | not applicable: no `unsafe` |
| Benchmarks, assurance report, security review record (VER31 F4/F6/F10) | pending |

### Weakness matrix (`code/specs/data/weakness-registry-v2.json`, 29 classes)

Test paths are relative to `tests/` unless they start with `src/`.  An empty attack-test cell carries a one-line reason.

| Class | Status | Attack test | What closes it |
|---|---|---|---|
| CWE-416 Use After Free | excluded | `hostile_input.rs::hostile_repeated_runs_are_deterministic_so_no_ambient_state_leaks_between_runs` | `forbid(unsafe_code)`; analyzer `unsafe_code=absent`. Rung `tested`. |
| CWE-787 Out-of-bounds Write | excluded | `hostile_input.rs::observed_4_kib_of_nops_diverges_at_the_pc_wrap`, `hostile_program_over_4_kib_is_refused_before_any_oracle_runs` | `forbid(unsafe_code)`; image length checked before any copy. `tested`. |
| CWE-125 Out-of-bounds Read | excluded | `hostile_input.rs::hostile_two_byte_instruction_at_the_last_rom_byte`, `hostile_every_single_byte_program_is_survived` | `forbid(unsafe_code)`; analyzer. `tested`. |
| CWE-415 Double Free | excluded | `hostile_input.rs::hostile_repeated_runs_are_deterministic_so_no_ambient_state_leaks_between_runs` | `forbid(unsafe_code)`; no manual deallocation. `tested`. |
| CWE-476 NULL Pointer Dereference | excluded | `hostile_input.rs::hostile_oracle_count_limits` (zero oracles, empty slices) | No raw pointers; `Option`/`Result` only. `tested`. |
| CWE-190 Integer Overflow to Buffer Boundary | pending | `hostile_oracles.rs::hostile_out_of_range_values_do_not_overflow_or_panic`; `src/adapters.rs::tests::build_state_rejects_every_malformed_shape_without_panicking`; `hostile_input.rs::hostile_step_bound_u64_max_is_refused` | Checked narrowing (`try_from`) and a step counter bounded by `MAX_STEP_BOUND`; a proof that no overflow is reachable (W1/W2) is pending. |
| CWE-78 OS Command Injection | not-applicable |  | No process API exists (analyzer: no `proc` capability); nothing to attack. |
| CWE-89 SQL Injection | not-applicable |  | No database client; nothing to attack. |
| CWE-22 Path Traversal | not-applicable |  | The library opens no path (no `fs` capability); path attacks live in the `ingot4-golden` matrix. |
| CWE-79 Cross-Site Scripting (XSS) | not-applicable |  | No web or UI output. |
| CWE-94 Code Injection / Eval | not-applicable |  | No eval, plugin or dynamic code path exists; oracles are trait objects supplied by the caller. |
| CWE-116 Improper Output Encoding | discharged | `hostile_oracles.rs::hostile_mnemonic_with_control_characters_cannot_forge_report_lines` | Mnemonics reduced to <= 8 ASCII alphanumerics; oracle error text, oracle names and mutation labels pass a printable-ASCII whitelist and a 120-character cap (`hostile_oracle_names_are_sanitised_and_the_diff_is_still_produced`, `mutation_control.rs::hostile_mutation_labels_are_sanitised_and_capped`, `hostile_mutant_names_in_errors_are_sanitised`). `tested`. |
| CWE-117 Log Injection | discharged | `hostile_oracles.rs::hostile_mnemonic_with_control_characters_cannot_forge_report_lines`, `hostile_one_megabyte_error_text_is_truncated_in_the_report`, `hostile_one_megabyte_error_text_in_a_total_failure_is_truncated`, `hostile_unicode_format_characters_never_reach_a_report` | As 116: only printable ASCII reaches a report line (a whitelist, so Unicode format and separator characters such as U+202E and U+2028 are removed too). `tested`. |
| CWE-400 Uncontrolled Resource Consumption | discharged | `hostile_input.rs::hostile_maximum_step_bound_on_a_never_halting_machine_stops_at_the_bound`, `hostile_step_bound_u64_max_is_refused`, `hostile_program_over_4_kib_is_refused_before_any_oracle_runs`, `hostile_oracle_count_limits`, `mutation_control.rs::the_mutant_count_bound_is_exact` | Hard limits (4 KiB, 1,000,000 steps, 8 oracles, 100,000 mutants, 5-row ring buffer). Rung `bounded`; a `steps` bound proof (W1/W2) would raise it. |
| CWE-409 Decompression Bomb | not-applicable |  | No decompressor or archive reader. |
| CWE-674 Uncontrolled Recursion | discharged | `hostile_input.rs::hostile_unbounded_recursion_in_the_guest_wraps_the_stack_and_is_still_bounded`, `adapters.rs::observed_four_deep_call_overwrites_the_oldest_return_address` | The crate is iterative (one bounded loop); guest recursion is bounded by `max_steps`. `bounded`. |
| CWE-1333 Inefficient Regular Expression (ReDoS) | not-applicable |  | No regular expressions. |
| CWE-407 Inefficient Algorithmic Complexity | discharged | `hostile_oracles.rs::hostile_eight_way_disagreement_stays_cheap`, `hostile_input.rs::hostile_maximum_step_bound_on_a_never_halting_machine_stops_at_the_bound` | Work is steps x oracles (<= 8,000,000 row comparisons) plus an O(n^2) scan with n <= 8 only on a divergence. `bounded`. |
| CWE-208 Observable Timing Discrepancy | not-applicable |  | Handles no secrets; no secret-dependent comparison. |
| CWE-330 Use of Insufficiently Random Values | not-applicable |  | Uses no randomness (the fuzz tests use a fixed seed on purpose). |
| CWE-327 Use of Broken or Risky Cryptographic Algorithm | not-applicable |  | No cryptography. |
| CWE-326 Inadequate Encryption Strength | not-applicable |  | No cryptography. |
| CWE-362 Concurrent Execution Race Condition | excluded | `hostile_input.rs::hostile_repeated_runs_are_deterministic_so_no_ambient_state_leaks_between_runs` | No threads, statics or interior mutability; exclusive `&mut` access to oracles. Analyzer: no `thread` capability. `tested`. |
| CWE-367 Time-of-check Time-of-use (TOCTOU) Race Condition | not-applicable |  | The library touches no file. |
| CWE-502 Deserialization of Untrusted Data | not-applicable |  | The library parses nothing; its inputs are a byte slice and integers. Hex/JSON parsing is in `ingot4-golden`. |
| CWE-1321 Prototype Pollution | not-applicable |  | Rust; no dynamic object model. |
| CWE-20 Improper Input Validation | discharged | `hostile_input.rs` (empty, oversize, bound 0 and `u64::MAX`, oracle counts), `hostile_fuzz.rs::hostile_fuzz_arbitrary_bytes_end_in_clean_values` | Every size checked before any oracle runs; typed `LockstepError`; the fuzz corpus never panics. `tested`. |
| CWE-843 Access of Resource Using Incompatible Type (Type Confusion) | excluded | `src/adapters.rs::tests::build_state_rejects_every_malformed_shape_without_panicking` | Typed `ArchState`; adapters reject wrong-shaped vectors. `tested`. |
| CWE-704 Incorrect Type Conversion or Cast | discharged | `src/adapters.rs::tests::build_state_rejects_every_malformed_shape_without_panicking`, `hostile_oracles.rs::hostile_out_of_range_values_do_not_overflow_or_panic` | PC > `u16::MAX` and pointer > 255 are errors, values are never masked or wrapped. `tested`. |

### Weakness-matrix additions for the mutation sweep (security review of this branch)

| Class | Status | Attack test | What closes it |
|---|---|---|---|
| Vacuous evidence: a sweep that reports 100% kills for a wrong design | discharged | `mutation_control.rs::a_healthy_but_wrong_mutable_oracle_is_refused_with_baseline_diverged` | Baseline run before any mutant. `tested`. |
| Mutation silently lost by `reset()` (every mutant runs healthy) | discharged for honest `active_mutation()` | `mutation_control.rs::a_mutable_oracle_whose_reset_clears_the_mutation_is_detected` | Post-reset `active_mutation()` check; a lying adapter is not detectable and is trusted code. `tested`. |
| CWE-400 unbounded mutant count | discharged | `mutation_control.rs::the_mutant_count_bound_is_exact` | `MAX_MUTANTS`, checked before any run (both sides of the boundary tested). `bounded`. |
| CWE-400 unbounded sweep work | discharged | `mutation_control.rs::the_total_work_bound_is_exact`, `hostile_the_largest_mutant_count_at_the_largest_step_bound_is_refused` | `MAX_SWEEP_STEPS` caps `(mutants + 1) * max_steps` with `checked_mul`, checked before any run (both sides of the boundary tested). `bounded`. |
