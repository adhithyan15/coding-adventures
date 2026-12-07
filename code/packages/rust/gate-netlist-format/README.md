# `gate-netlist-format`

HNL — the Hardware NetList format. The canonical interchange format of the ASIC
synthesis pipeline.

A netlist is the answer to "what gates, wired how?" It sits *below* the HIR
(which still has `if` and `+` in it) and *above* physical layout (which has
rectangles and metal layers). Everything in the back end either produces one of
these or consumes one, which is exactly why it deserves its own crate rather than
living inside whichever tool happened to need it first.

```
HIR  →  (synthesis)  →  HNL[GENERIC]  →  (tech-mapping)  →  HNL[STDCELL]
                                                                │
                                            asic-floorplan  ◄───┘
                                            asic-placement
                                            asic-routing
                                            gdsii-writer
```

---

## Two levels, one type

A `Netlist` carries a `Level`, and the level is the whole story about how
abstract it is:

| Level | Instances name | Produced by | Meaning |
|-------|----------------|-------------|---------|
| `GENERIC` | built-in cells — `AND2`, `OR2`, `DFF`, … | `synthesis` | Technology-independent primitives. Correct logic, no silicon committed to yet |
| `STDCELL` | real library cells — `sky130_fd_sc_hd__and2_1` | `tech-mapping` | One-to-one with physical standard cells in an actual process |

Keeping both levels in one type — rather than two near-identical structs — is
what lets the validator, the statistics pass and the JSON codec be written once.
`BUILTIN_CELL_TYPES` and `CellTypeSig` define the GENERIC vocabulary, so
"is `AND3` a real primitive, and how many pins does it have?" has a single
answer.

## The JSON schema (`format: "HNL"`, `version: "0.1.0"`)

```json
{
  "format": "HNL", "version": "0.1.0", "level": "generic", "top": "adder4",
  "modules": {
    "adder4": {
      "ports": [{"name": "a", "dir": "input", "width": 4}],
      "nets":  [{"name": "_n0", "width": 1}],
      "instances": [{"name": "xor_0", "type": "XOR2",
                     "connections": {"A": {"net": "a", "bits": [0]},
                                     "B": {"net": "b", "bits": [0]},
                                     "Y": {"net": "_n0", "bits": [0]}}}]
    }
  }
}
```

Note that a connection is a `NetSlice` — a net *plus a bit list* — not just a net
name. Buses are first-class, so wiring bit 2 of a 4-bit bus to a single-bit cell
pin is expressible directly instead of requiring the producer to pre-split every
bus into scalar nets.

## API surface

| Item | Role |
|------|------|
| `Netlist`, `Module`, `Instance`, `Net`, `Port`, `NetSlice`, `Direction`, `Level` | The data model |
| `NetlistError` | Parse / construction failures, named rather than stringly-typed |
| `ValidationReport` | Structural checks — R1-R11, R13 (unknown cells, widths, drivers, cycles) |
| `Netlist::flatten` | Inline the hierarchy into the top module |
| `NetlistStats` | Cell and net counts, for pipeline reporting |
| `BUILTIN_CELL_TYPES`, `CellTypeSig` | The GENERIC cell vocabulary and pin signatures |

## Flattening

`Netlist::flatten() -> Result<Netlist, NetlistError>` inlines every instance of
a user module, leaving only the top module with built-in cells. Simulators and
AIG importers want that flat view.

```text
top: u1 : inv2 (i=x, o=mid)        flat top: u1_a : NOT (A=x,    Y=u1_t)
inv2: a: NOT i->t ; b: NOT t->o               u1_b : NOT (A=u1_t, Y=mid)
```

Naming: hierarchical names are joined with `_` (`u_fa0_u_x1`, nets
`u_fa0_axb`); a clash gets a `_1`, `_2`, ... suffix. Top-level names are never
touched, so flattening a flat netlist is the identity. Connections are
resolved bit by bit (`bits[i]` is pin bit `i`), so multi-bit ports and slices
work. Errors: `UnknownTop`, `UnknownModule`, `Recursive`, `WidthMismatch`,
`Malformed`.

## Resource limits

HNL arrives as untrusted JSON, and a tiny document can describe an enormous
circuit (a 4-billion-bit net; 60 modules each instantiating the next twice).
These public constants bound every analysis and are enforced by `from_json`,
`validate()` and `flatten()`:

| Constant | Value | Meaning |
|---|---|---|
| `MAX_WIDTH` | 65 536 | width of one port or net must be `1..=MAX_WIDTH` (0 is rejected too) |
| `MAX_FLAT_BITS` | 8 000 000 | declared bits per module; net bits a flattened netlist may hold |
| `MAX_FLAT_CELLS` | 1 000 000 | instances (user-module and built-in) `flatten` may expand |
| `MAX_HIER_DEPTH` | 256 | module nesting depth `flatten` follows |
| `MAX_FLAT_WORK` | 50 000 000 | elementary steps (connection bits resolved, port/net bits bound) `flatten` may spend |
| `MAX_FLAT_BYTES` | 256 MiB | bytes of names and cloned instance parameters `flatten` may emit |
| `MAX_NAME_LEN` | 256 | longest module/port/net/instance/pin/cell-type name |
| `MAX_TOTAL_BITS` | 32 000 000 | declared bits across all modules |
| `MAX_JSON_BYTES` | 64 MiB | largest document `from_json` parses; callers should also cap what they read from disk/network to about this size before calling |

`validate()` additionally caps whole-design analysis (50M graph edges, 4M
summary pairs, 200M search steps in total) and drops module summaries once
every parent has been analysed; past a cap R10 is skipped with a warning.

Violations are `NetlistError::LimitExceeded` from `from_json`/`flatten`, and
`LIMIT:` errors from `validate()` (which then skips the bit-level rules).
`validate()` analyses each module once, children first, so it is linear in the
design and cannot blow up on exponential hierarchies. Per-module graph and
summary size are bounded too; if a bound is hit, R10 is skipped with a warning.

## Validation rules

`validate()` implements R1-R7, R11 and, at bit level, **R8** (at most one
driver per net bit; an all-`TBUF` bus is exempt), **R9** (every bit read by a
cell input pin is driven; error), **R10** (no combinational cycle; paths
through `DFF*`/`DLATCH` are cut, and child modules are summarised so a
registered child does not look cyclic; error, one cycle path reported) and
**R13** (every OUTPUT port bit is driven; warning, as in the spec). `INPUT`
port bits count as drivers; `INOUT` bits count as externally driven.

## Consumers

`synthesis` (produces GENERIC), `tech-mapping` (GENERIC → STDCELL), `drc-lvs`
and `fpga-place-route-bridge`.

## Testing

```sh
cargo test -p gate-netlist-format -- --nocapture
```

## Weakness matrix

One row per class of the weakness registry v2
(`code/specs/data/weakness-registry-v2.json`, 29 classes). Status words:
`excluded (analyzer)` means the capability analyzer plus
`#![forbid(unsafe_code)]` make the class impossible by construction (see
`effect_certificate.json`); `attacked: tested` means a test runs the attack and
pins the observed result (a clean `Err`, a bounded result, or documented
acceptance); `not applicable` carries its reason; `pending` names what closes it.
**Nothing here is claimed as proved**: every `attacked: tested` row is evidence
from tests, not a proof. Bounded-heap and bounded-steps *proofs* are pending the
Warrant track (W1/W2), and the full `assurance_report.json` is pending a Warrant
document for this crate. Tests marked `OBSERVED:` in the test sources record
surprising-but-acceptable behaviour (JSON output not HTML-escaped; BOM rejected;
a cycle longer than `MAX_HIER_DEPTH` reports the
depth limit before recursion; unknown-field junk is skipped iteratively by
serde_json).

| CWE | Class | Status | Attack test |
|---|---|---|---|
| 416 | Use After Free | excluded (analyzer) | `hostile_injection_encoding_misc::cwe476_415_416_no_pointer_misuse_is_reachable_from_the_fuzz_corpus`; `hostile_fuzz::*` |
| 787 | Out-of-bounds Write | excluded (analyzer) | `hostile_cwe190_704_arithmetic::cwe125_cwe787_out_of_range_indices_never_panic_in_any_entry_point`; `hostile_fuzz::*` |
| 125 | Out-of-bounds Read | excluded (analyzer) | same as 787; `hostile_cwe190_704_arithmetic::cwe190_bit_indices_around_the_integer_limits` |
| 415 | Double Free | excluded (analyzer) | `cwe476_415_416_*` (as 416) |
| 476 | NULL Pointer Dereference | excluded (analyzer) | `cwe476_415_416_*` (as 416); `hostile_fuzz::*` |
| 190 | Integer Overflow to Buffer Boundary | attacked: tested (+ excluded (analyzer) for the memory-corruption outcome) | `hostile_cwe190_704_arithmetic::cwe190_*` |
| 78 | OS Command Injection | excluded (analyzer: no process capability) | `hostile_injection_encoding_misc::cwe78_89_22_94_117_116_hostile_names_are_inert_data` |
| 89 | SQL Injection | not applicable: no database or query code | same probe as 78 (`; DROP TABLE`-style names are inert) |
| 22 | Path Traversal | excluded (analyzer: no filesystem capability) | `cwe78_89_22_*` (`../../etc/passwd` names inert); `cwe22_a_filename_is_not_a_document` |
| 79 | Cross-Site Scripting | not applicable: no HTML output; OBSERVED that JSON output does not HTML-escape | `cwe79_116_json_output_encoding` |
| 94 | Code Injection / Eval | not applicable: nothing is evaluated; parameters are inert JSON | `cwe94_1321_843_parameters_are_inert_json` |
| 116 | Improper Output Encoding | attacked: tested | `cwe79_116_json_output_encoding`; `cwe116_unicode_escape_edge_cases_in_input` |
| 117 | Log Injection | attacked: tested (found and fixed: diagnostics now escape control/bidi characters and are length-capped) | `cwe117_diagnostics_never_contain_raw_control_characters`; `cwe117_exact_escaping_of_a_forged_log_line`; `cwe117_overlong_messages_are_truncated` |
| 400 | Uncontrolled Resource Consumption | attacked: tested; pending: Warrant W1/W2 bounded-heap and steps proof | `hostile_cwe400_770_resources::*`; `hostile_report_caps_and_shadowing::*`; `test_limits::*`; `test_limits_work::*` |
| 409 | Decompression Bomb | not applicable: nothing is decompressed (amplification via declared sizes is CWE-400/770) | `cwe409_no_decompression_and_a_bomb_shaped_document_is_bounded` |
| 674 | Uncontrolled Recursion | attacked: tested; pending: Warrant proof of the depth bound | `hostile_cwe674_recursion::*`; `hostile_cwe502_deserialization::cwe502_deep_nesting_*` |
| 1333 | ReDoS | not applicable: no regular expressions | `cwe1333_regex_shaped_names_cost_nothing_special` |
| 407 | Inefficient Algorithmic Complexity | attacked: tested; pending: Warrant W1/W2 steps proof | `hostile_cwe407_complexity::*` |
| 208 | Observable Timing Discrepancy | not applicable: no secrets are handled | (blank: no secret-dependent operation exists to attack) |
| 330 | Insufficiently Random Values | not applicable: no randomness used | (blank: the library draws no random values; nothing to attack) |
| 327 | Broken or Risky Crypto | not applicable: no cryptography | (blank: no cryptographic code) |
| 326 | Inadequate Encryption Strength | not applicable: no cryptography | (blank: no cryptographic code) |
| 362 | Race Condition | attacked: tested (no shared mutable state; `Send + Sync` plain data, `forbid(unsafe_code)`) | `cwe362_shared_netlist_can_be_analysed_from_many_threads` |
| 367 | TOCTOU | not applicable: no filesystem; no state cached between calls | `cwe367_no_check_result_is_cached_between_calls` |
| 502 | Deserialization of Untrusted Data | attacked: tested (duplicate keys rejected in every map, so no first-wins/last-wins interpretation conflict, CWE-436) | `hostile_cwe502_deserialization::*` (incl. `cwe502_436_duplicate_map_keys_are_rejected_in_every_map`) |
| 1321 | Prototype Pollution | not applicable: Rust, typed structs | `cwe502_json_is_data_only_no_type_names_or_callbacks`; `cwe94_1321_843_*` |
| 20 | Improper Input Validation | attacked: tested (incl. CWE-436 duplicate-key interpretation conflict; canonical form: `to_json` writes map keys sorted, so equal netlists give equal bytes) | `hostile_cwe20_input_validation::*` (incl. `cwe20_canonical_form_*`, `cwe20_zero_width_ports_*`); `hostile_fuzz::*` |
| 843 | Type Confusion | attacked: tested | `cwe843_type_confusion_between_json_types`; `hostile_cwe20_input_validation::cwe20_wrong_types_for_every_field_are_rejected` |
| 704 | Incorrect Type Conversion or Cast | attacked: tested | `hostile_cwe190_704_arithmetic::cwe704_*`; numbers: `numbers_floats_negatives_and_beyond_u64` |

Real defects the attack tests found and this change fixed: duplicate map keys
(modules, connections, parameters) were silently resolved last-wins and are now
rejected; unescaped control
characters in diagnostics (CWE-117), a quadratic R11 recursion check and a
quadratic R7 net lookup (CWE-407), an unbounded `NetSlice::range` allocation
(CWE-770), a semantic gap where an undriven child output looked driven in the
parent (found by the fuzzer).

## Quality gates

| Gate | Status |
|---|---|
| `#![forbid(unsafe_code)]` at the crate root | pass |
| `required_capabilities.json` (`capabilities: []`, pure library, no fs/env/time/randomness) | pass |
| Capability analyzer `--dir .`, `--check-module`, `--verify-cert effect_certificate.json` (in `BUILD` and `BUILD_windows`) | pass |
| Line coverage >= 95% | pass: 98.84% (`cargo llvm-cov`-style, see below) |
| Branch coverage >= 95% | pass: 97.73% (220 branches, 5 missed) |
| Seeded fuzz / hostile-input tests on `from_json`, `validate`, `flatten` | pass (`tests/hostile_fuzz.rs`; `HNL_FUZZ_ITERS` env var runs longer) |
| Integration round trip JSON -> validate -> flatten -> validate -> JSON | pass (`tests/test_integration.rs`) |
| clippy `-D warnings`, rustfmt | pass |
| Third-party runtime dependencies (VER31 F8: zero) | PENDING: serde and serde_json (the analyzer reports them as unanalyzed dependencies); not addressed here |
| Bounded heap / bounded steps proofs | PENDING: Warrant W1/W2 |
| `assurance_report.json` | PENDING: needs a Warrant document for this crate |
| Miri | not applicable: no `unsafe` |

Tarpaulin cannot measure branch coverage (`--branch` is "NOT IMPLEMENTED"), so
branch numbers come from rustc's LLVM instrumentation:

```sh
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch" \
  LLVM_PROFILE_FILE='prof/p-%p-%m.profraw' cargo test -p gate-netlist-format
llvm-profdata merge -sparse prof/*.profraw -o all.profdata
llvm-cov report --instr-profile=all.profdata --show-branch-summary <test binaries as --object>
```

(`rustup component add llvm-tools` provides `llvm-profdata`/`llvm-cov`.) The 5
missed branches are defensive: the multi-net pin guard in `flatten` (builtin
pins are all 1 bit wide), the cumulative edge budget (50M edges), and similar.
