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

## The JSON layer (no third-party crates)

`src/json.rs` holds all of the JSON handling, written out longhand:

```text
text --prescan (depth, container count, "-0")--> bounded_json::parse --> JsonValue tree
     --Fields / strict_map (duplicate fields and keys refused)--> Netlist
Netlist --Emitter (streaming, sorted maps)--> text
```

`Instance::parameters` values are `JsonValue` (re-exported from
`coding_adventures_bounded_json`); build them with `JsonValue::from(7)` or the
`json!` macro of that crate. `Netlist::to_json` / `to_json_pretty` now return
`Result<String, NetlistError>`; `NetlistError::Json` carries a `JsonError`.
The output bytes are exactly what the serde-era code wrote, for every document the reader accepts and every hand-built netlist without float parameters (the writer refuses a float parameter, and an object parameter with a duplicate key, with a typed `Json` error; a float cannot be in a loadable document).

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
| `MAX_WIDTH` | 4 096 | width of one port or net must be `1..=MAX_WIDTH` (0 is rejected too) |
| `MAX_FLAT_BITS` | 1 000 000 | declared bits per module; net bits a flattened netlist may hold |
| `MAX_MODULES` | 4 096 | modules in one netlist, refused as entries arrive in the reader and in `check_limits` (about 10x the largest planned hierarchy; hnl-builder's `max_modules` default) |
| `MAX_FLAT_CELLS` | 100 000 | instances (user-module and built-in) `flatten` may expand |
| `MAX_HIER_DEPTH` | 64 | module nesting depth `flatten` follows |
| `MAX_FLAT_WORK` | 5 000 000 | elementary steps (connection bits resolved, port/net bits bound) `flatten` may spend |
| `MAX_FLAT_BYTES` | 128 MiB | charged memory `flatten` may hold: names, cloned parameters, and realistic per-net (128 B), per-bound-bit (24 B) and per-scope-entry (64 B) costs, and per cloned record 192 B + 16-rounded key and value per parameter, 176 B + rounded key, net and bits per connection, 192 B + rounded name per instance (derived from hashbrown bucket size at partial load plus malloc 16-byte granules); credited back when a hierarchy frame is left |
| `MAX_NAME_LEN` | 256 | longest module/port/net/instance/pin/cell-type name |
| `MAX_TOTAL_BITS` | 4 000 000 | declared bits across all modules |
| `MAX_JSON_BYTES` | 4 MiB | largest document `from_json` parses; callers should also cap what they read from disk/network to about this size before calling |
| `MAX_JSON_CONTAINERS` | 500,000 | most arrays and objects in a document, counted by the pre-scan before the value tree is built (a real 4 MiB document has at most about 262,000) |
| `MAX_JSON_DEPTH` | 12 | deepest array/object nesting `from_json` accepts (a real document is 8 deep; parameters are scalars, so nothing nests below the document structure) |
| `MAX_PARAMS_PER_INSTANCE` | 64 | parameters on one instance; each is an integer (i64) or a string of at most `MAX_NAME_LEN` bytes, with a key of at most `MAX_NAME_LEN` bytes (spec: `dict[str, int \| str]`) |
| `MAX_PARAMS_TOTAL` | 100 000 | parameters in a whole document, so that cloning them stays inside the byte budget |
| `MAX_DIAGNOSTICS_PER_RULE` | 100 | most messages one rule reports per module; then one "at least N further violations suppressed" note |
| `MAX_DIAGNOSTICS` | 1 000 | most errors (and, separately, most warnings) `validate()` returns; then one "report truncated" line |

The defaults are about 10x what any planned chip needs. `validate()` additionally caps whole-design analysis (1M graph edges, 200k summary pairs and 10M search steps per module; 5M, 400k and 20M in total) and drops module summaries once
every parent has been analysed; past a cap R10 is skipped with a warning.

The *output* of `validate()` is bounded as well: a document of a few hundred
kilobytes can contain millions of violations (every instance of a 3000-port
module left bare is 3000 R3 errors), so each rule stops after
`MAX_DIAGNOSTICS_PER_RULE` messages per module (and stops *looking*, so the
work is bounded too), the whole report holds `MAX_DIAGNOSTICS` errors and as
many warnings, and names inside messages are clipped to 64 characters.
Errors and warnings have separate budgets, so a flood of warnings can never
make an invalid netlist report no errors. Diagnostics come out in a fixed
order (modules sorted by name for R1-R7, children-first for R8-R13).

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
depth limit before recursion; unknown-field junk is parsed by the bounded
in-repo parser, so a number beyond `u64` or a lone surrogate escape is refused even there).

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
| 94 | Code Injection / Eval | not applicable: nothing is evaluated; parameters are inert integers and short strings, never nested | `cwe94_1321_843_parameters_are_inert_json`; `hostile_params::*` |
| 116 | Improper Output Encoding | attacked: tested | `cwe79_116_json_output_encoding`; `cwe116_unicode_escape_edge_cases_in_input` |
| 117 | Log Injection | attacked: tested (found and fixed: diagnostics now escape control, bidi, line/paragraph-separator, word-joiner, tag, soft-hyphen, Khmer vowel, Mongolian and Ogham, shorthand-format, variation-selector, Hangul/braille filler, no-break and typographic space characters, and other invisible format characters and are length-capped) | `cwe117_diagnostics_never_contain_raw_control_characters`; `cwe117_exact_escaping_of_a_forged_log_line`; `cwe117_overlong_messages_are_truncated`; `hostile_amplifiers::amp_invisible_format_characters_are_escaped_in_diagnostics` |
| 400 | Uncontrolled Resource Consumption | attacked: tested; every loop and allocation is listed in the audit table below; pending: Warrant W1/W2 bounded-heap and steps proof | `hostile_amplifiers::*`; `hostile_cwe400_770_resources::*`; `hostile_report_caps_and_shadowing::*`; `test_limits::*`; `test_limits_work::*` |
| 409 | Decompression Bomb | not applicable: nothing is decompressed (amplification via declared sizes is CWE-400/770) | `cwe409_no_decompression_and_a_bomb_shaped_document_is_bounded` |
| 674 | Uncontrolled Recursion | attacked: tested (`flatten`'s descent is iterative, so native stack use does not depend on `MAX_HIER_DEPTH`; the one remaining recursion, the JSON parser's, is bounded by `MAX_JSON_DEPTH`); pending: Warrant proof of the depth bound | `hostile_cwe674_recursion::cwe674_flatten_and_validate_at_max_depth_on_a_64k_stack`; `::cwe674_depth_over_the_limit_is_a_clean_error_on_a_64k_stack`; `::cwe674_module_cycles_and_json_nesting_on_a_64k_stack` (all three on a 64 KiB thread stack, debug build); `::cwe674_*` (rest); `hostile_cwe502_deserialization::cwe502_deep_nesting_*` |
| 1333 | ReDoS | not applicable: no regular expressions | `cwe1333_regex_shaped_names_cost_nothing_special` |
| 407 | Inefficient Algorithmic Complexity | attacked: tested (per-instance summary and pin-list work is indexed and charged; R3 walks only the cell's input pins; see the audit table); pending: Warrant W1/W2 steps proof | `hostile_cwe407_complexity::*`; `hostile_amplifiers::amp_e1_*` .. `amp_e4_*`, `amp_one_instance_connecting_fifty_thousand_ports_is_linear`, `amp_many_instances_of_a_many_port_module_do_not_copy_its_pins`, `amp_flatten_charges_nets_that_shadow_a_port` |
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

Round 3 of security review found, and this change fixed: unbounded
`validate()` output (R2-R7 pushed one string per violation: 215 MB from a
156 KB document, an OOM kill from 1 MB), an uncharged per-instance walk over a
child's summary pairs, two quadratic port lookups plus per-instance clones of
every port name, `flatten`'s native recursion (a debug build overflowed a
256 KiB stack), an uncharged net loop and prefix copy in `flatten`, and an
incomplete set of invisible characters in diagnostics. Found while testing the edge cases: a document that defines
a module with a built-in's name (say `BUF`) was treated as the built-in by
validation but as the user module by `flatten`; built-in names now win
everywhere (and are never child modules for R10/R11). The JSON layer is in-repo
(`src/json.rs`), so there are no third-party cargo features to flip; the old
feature tripwire became `amp_json_layer_keeps_parameter_objects_sorted_and_numbers_exact`.

Real defects the attack tests found and this change fixed: duplicate map keys
(modules, connections, parameters) were silently resolved last-wins and are now
rejected; unescaped control
characters in diagnostics (CWE-117), a quadratic R11 recursion check and a
quadratic R7 net lookup (CWE-407), an unbounded `NetSlice::range` allocation
(CWE-770), a semantic gap where an undriven child output looked driven in the
parent (found by the fuzzer).

## Loop and allocation audit (CWE-400 / CWE-407 / CWE-770 / CWE-674)

Security review kept finding one amplifier per round, so this is the whole
list: **every loop and every allocation in `src/` whose trip count or size
depends on the input**, what bounds it, and the test that attacks it. It is
the substitute for the pending Warrant W1/W2 bounded-heap and bounded-steps
proofs, and **is itself only a review plus tests, not a proof**. "O(input)"
means the cost is at most a small constant times the size of the document
(or, for a programmatic netlist, of the structure the caller already built),
with the argument given; anything not O(input) must name a limit.

Test names are in `tests/hostile_amplifiers.rs` (`amp_*`) unless a file is
named. `L-` rows are limits, `R-` rows are recursion.

### `netlist.rs` (data model, JSON, `validate` front end)

| Location | What bounds it | Attack test |
|---|---|---|
| `from_json`: document size | `MAX_JSON_BYTES`, checked before anything is read | `test_limits_work::oversized_json_is_refused_before_parsing` |
| `json_depth_exceeds` (pre-scan) | O(input): one byte pass, iterative; returns at depth `MAX_JSON_DEPTH`+1 | `hostile_cwe674_recursion::cwe674_json_nesting_*` |
| JSON read (`json::prescan`, `bounded_json::parse`, `Fields`, `strict_map`, `read_params`) | O(input); recursion depth at most `MAX_JSON_DEPTH` (R-2); the pre-scan refuses a document with more than `MAX_JSON_CONTAINERS` (500,000) arrays and objects before any tree is built, so the tree stays under the 256 MB bound, at most about 170 MB of heap (worst shape found by review: about 166 MB, from arrays sized 2^k+1 so each `Vec` is twice over-allocated; 499,997 one-member objects in 4.0 MB: 132 MB; flat scalar arrays 67 MB; the densest real 4 MiB document 64 MB), is dropped before validation, and a 4 MiB nested-array document that used to peak at about 281-317 MB resident is refused with no tree; duplicate-key `HashMap` holds at most the keys of the input | `hostile_cwe502_deserialization::*`; `hostile_fuzz::*`; `hostile_json_memory` |
| `from_json`: restore module names | O(modules x name length) <= input | `cwe400_many_small_modules_validate_in_bounded_time` |
| `check_limits`: declarations, names, connections | O(declarations + instances + connections); returns at `cap` messages (cap 1 for `from_json` and `flatten`, `MAX_DIAGNOSTICS_PER_RULE`+1 for `validate`); sums use `u64` | `amp_limit_checks_stop_at_the_cap`; `test_limits::*`; `test_limits_work::overlong_names_are_rejected_everywhere` |
| `check_limits`: parameter shape and counts | O(parameters), at most 64 examined per instance, total capped at `MAX_PARAMS_TOTAL`; refuses non-integer/non-string values, strings or keys over `MAX_NAME_LEN` | `hostile_params::programmatic_*`, `the_document_total_cap_is_enforced`; `hostile_cwe674_recursion::cwe674_programmatic_deep_parameter_values_*` |
| `validate_netlist`: sort of module names | O(M log M) | `cwe400_many_small_modules_validate_in_bounded_time` |
| `validate_module`: name sets and width maps | O(ports + nets) once per module | `hostile_cwe407_complexity::cwe407_dense_and_long_graphs_validate` |
| R2 loop over instances | O(instances); messages capped by the sink | `amp_r2_unknown_cells_are_bounded` |
| R3: input pins of the cell | O(the cell's INPUT pins) via the precomputed `PinTable.inputs`, never its output pins (round 4: 200k output ports x 100k instances was 20 G steps); stops at the cap | `amp_r3_output_heavy_module_times_many_instances`; `amp_r3_ports_times_instances_is_bounded`; `amp_one_instance_with_a_hundred_thousand_unconnected_inputs` |
| R4-R7: sorted connection list, per-connection checks | O(k log k) per instance for k connections; R7's bit loop is O(bits of the slice) and stops at the cap | `amp_r4_*`, `amp_r5_*`, `amp_r6_*`, `amp_r7_*` |
| R11 emission | O(recursive modules), stops at the cap; detection is the linear Tarjan pass below | `cwe674_module_recursion_is_rejected_not_followed` |
| diagnostics text (`clip`, `q`) | a name contributes at most 64 characters to a message, so one message is O(1) | `amp_long_names_do_not_inflate_diagnostics` |
| `sanitize_message` | O(min(length, `MAX_MESSAGE_CHARS`)) | `hostile_injection_encoding_misc::cwe117_*`; `amp_invisible_format_characters_*` |
| `NetlistError` `Display` | O(length of the strings the error carries), which are document strings (<= input) or names already limited to `MAX_NAME_LEN`; output cut to `MAX_MESSAGE_CHARS` | `test_limits::error_display_mentions_the_limit` |
| `to_json` / `sorted_map` | O(n log n) in the netlist the caller already holds | `cwe20_canonical_form_*` |
| `stats()` | O(instances); one allocation per instance, each <= a name, freed at once | `test_netlist::*` |
| `Module::port` / `Module::net` | linear public helpers; **no code in this crate calls them** (hash maps are used instead), so callers decide how often | n/a |

### `diag.rs` (bounded report)

| Location | What bounds it | Attack test |
|---|---|---|
| `Sink::emit` per rule | `MAX_DIAGNOSTICS_PER_RULE` per (module, rule); the message closure runs only when there is room | `amp_r3_*` ... `amp_r8_many_bad_bits_are_capped` |
| `Sink` global budget | `MAX_DIAGNOSTICS` errors and, separately, as many warnings (+ one "report truncated" line each); a flood of warnings cannot hide an error | `amp_global_budget_caps_the_whole_report`; `amp_a_flood_of_warnings_cannot_hide_an_error` |
| `Sink::state` / `flush` | linear in the number of distinct rule tags (a fixed dozen of static strings) | same |

### `analysis.rs` (R8 R9 R10 R13, R11)

| Location | What bounds it | Attack test |
|---|---|---|
| `CellTable::new` | O(total ports + built-in pins); built once per `validate`/`flatten`; borrows names, copies none | `amp_one_instance_connecting_fifty_thousand_ports_is_linear`; `amp_many_instances_of_a_many_port_module_do_not_copy_its_pins` |
| `resolve_pins` | O(this instance's connections + bits); never scans the cell's pin list; one `Vec` per call, dropped at once | same two tests |
| `BitSpace::new` / per-bit arrays (`ndrivers`, `non_tbuf`, `ext_driven`, `stamp`) | `MAX_FLAT_BITS` declared bits per module (about 7 bytes per bit there), freed per module | `cwe770_bits_per_module_and_per_netlist` |
| `build_graph`: own input ports | O(port bits) <= `MAX_FLAT_BITS` | same |
| `build_graph`: driver counting | O(connected bits) = O(input) | `hostile_cwe407_complexity::cwe407_dense_and_long_graphs_validate` |
| `build_graph`: built-in cell edges | pins are 1 bit wide, so O(1) per cell; every edge goes through `add_edge` (`MAX_EDGES` per module, `MAX_TOTAL_EDGES` in all) | `test_limits_work::summary_budget_is_global_and_degrades_to_a_warning`; `a_parent_whose_graph_exceeds_the_edge_cap_skips_r10_with_a_warning` |
| `build_graph`: child summary | a run of pairs is opened only if both ports are connected; each run and pair visited is charged to `MAX_TOTAL_STEPS`, each edge to the edge budgets; an instance with no valid pin is skipped | `amp_e1_*`, `amp_e2_*`, `amp_e3_*`, `amp_e4_*`; `amp_summary_index_still_finds_cycles_through_hierarchy` |
| `summarize`: undriven-output set | its size is checked as it grows against `MAX_SUMMARY_PAIRS` and the whole-design pair budget | `a_child_with_millions_of_undriven_outputs_gets_no_summary` |
| `summarize`: `Csr`, search, pair list | O(bits + edges) bounded by `MAX_FLAT_BITS` / `MAX_EDGES`; search steps by `MAX_SUMMARY_STEPS` and `MAX_TOTAL_STEPS`; pairs by `MAX_SUMMARY_PAIRS` and `MAX_TOTAL_PAIRS`; output ports scanned per searched bit are charged by width | `summary_budget_is_global_and_degrades_to_a_warning` |
| `summarize`: sort and run index | O(pairs log pairs), pairs <= `MAX_SUMMARY_PAIRS` | `amp_e1_*` |
| `post_order`, `parents_left`, `child_modules` | O(M + I log I); explicit stack (R-3) | `cwe674_validate_does_not_recurse_on_deep_hierarchies` |
| R8 scan and `drivers_for` | scan O(bits) and stops at the cap + 1; `drivers_for` is ONE pass over the module for all <= 101 bad bits, naming `MAX_NAMED_DRIVERS` (8) drivers each and counting the rest | `amp_r8_names_few_drivers_and_counts_the_rest`; `amp_r8_many_bad_bits_are_capped` |
| R9 loop, R13 loop | O(connected bits), O(output port bits); both stop at the cap | `hostile_report_caps_and_shadowing::*` |
| `find_cycle` (Kahn + predecessor walk) | O(bits + edges); the walk visits a node at most once; the message names at most `MAX_NAMED_CYCLE` (64) nodes | `r10_*` in `test_flatten_rules` |
| `recursive_modules` (Tarjan) | O(M + I), iterative (R-4) | `cwe674_module_recursion_is_rejected_not_followed` |

### `flatten.rs`

| Location | What bounds it | Attack test |
|---|---|---|
| `Names::new`, `Names::unique` | O(ports + nets); amortised O(1) per call: a per-base counter, and a used name can be probed by one base only | `cwe407_name_collision_flood_stays_linear`; `cwe407_precomputed_collision_chain_is_one_probe_not_many` |
| `fresh_net` | charges `MAX_FLAT_BITS`, `MAX_FLAT_WORK` and `MAX_FLAT_BYTES` (net record 128 B + 2x name, scope entry 64 B + name + 24 B per bit; scope bytes credited back when the frame is popped) **before** it allocates; peak heap pinned by `hostile_memory` | `cwe770_bit_limit_on_flattened_netlist` |
| `step`: instance count | `MAX_FLAT_CELLS`; plus 1 + connections to `MAX_FLAT_WORK` per instance | `cwe770_cell_limit`; `cwe407_exponential_fan_out_hits_a_budget`; `cwe407_wide_fan_out_hits_a_budget` |
| `step`: connection loop, `resolve` | sorted keys O(k log k); each connection charges its bits to `MAX_FLAT_WORK` before resolving; `resolved` holds at most the child's port bits | `wide_port_chain_hits_the_work_budget` |
| `step`: recursion guard | `HashSet` lookup, O(1) (it was a scan of the path, O(depth) per instance) | `cwe674_*` |
| `step`: child ports loop | charges the port width (>= 1) each | `cwe770_work_limit_on_wide_rebinding` |
| `step`: child nets loop | **found by this audit**: nets that shadow a port were skipped without charge, so the loop was free per instance; now charges 1 per net, skipped or not | `amp_flatten_charges_nets_that_shadow_a_port` |
| `step`: `child_prefix` | **found by this audit**: a prefix of up to `MAX_HIER_DEPTH` names is copied per user instance; now charged to `MAX_FLAT_BYTES` | `amp_flatten_charges_the_prefix_copy_of_every_user_instance` |
| `strict_modules` / `check_limits`: module count | the `modules` map refuses entry `MAX_MODULES`+1 as it is read (before storing it); `check_limits` and `validate` check the count first, before sorting or building the `CellTable`, so per-module tables are bounded by 4 096 (360 000 empty modules: 108 MB resident from 4 MB of JSON before) | `hostile_modules::*`; `hostile_memory` section 7 |
| `step`: built-in copy, `param_size`, clone | the bytes it will copy are charged to `MAX_FLAT_BYTES` before `clone`: each parameter `PARAM_BYTES` (192) + 16-rounded key and value, each connection `CONN_BYTES` (176) + rounded key, net and bits, each instance `INST_BYTES` (192) (round 7: the flat name is stored in the copy, the used-names set and, on a clash, the counter map, and a connection stores the RESOLVED flat net name, which may be an ancestor's 256-byte net; all are now charged, as `SET_SLOT_BYTES` + rounded name per extra copy; 63 levels of 256-byte names with 8 100 cells peaked at 306-370 MB RSS and now stops at about 150 MB, `hostile_memory` pins counted heap and RSS; round 6: the first charge, `64 + key + value`, was about 3x too low once hashbrown buckets and malloc chunks are counted: 15 one-byte parameters on 6 600 cells x 30 copies peaked at 278 MB RSS; round 5: the old `json_size` undercharged nested values by 2-4x, a 3.8 MB object of 400k keys x 8 copies peaked at 318 MB; nested values no longer exist) | `cwe770_byte_limit_on_cloned_parameters`; `cloned_parameters_are_charged_against_the_byte_budget`; `hostile_params::cloning_parameters_stays_inside_the_byte_budget`; `hostile_memory` |
| `bits_of`, scopes | about 24 bytes per bit; the top scope is its module's declared bits (<= `MAX_FLAT_BITS`), the frames live at once are distinct modules (<= `MAX_TOTAL_BITS` declared bits in all) | `cwe770_bits_per_module_and_per_netlist` |
| `expand_all` frame stack | at most `MAX_HIER_DEPTH` frames, on the heap (R-1) | `cwe674_flatten_and_validate_at_max_depth_on_a_64k_stack` |
| output module | O(flat nets + flat instances), each charged above | `cwe770_*` |

### Recursion (CWE-674): every one is accounted for

| # | Where | Status | Test |
|---|---|---|---|
| R-1 | `flatten`'s descent | **iterative** since this round: an explicit `Vec` of frames. It was one native stack frame per level, and a debug build overflowed a 256 KiB stack at `MAX_HIER_DEPTH`; a depth cap alone is not a stack bound because the caller picks the stack | `cwe674_flatten_and_validate_at_max_depth_on_a_64k_stack`; `cwe674_depth_over_the_limit_is_a_clean_error_on_a_64k_stack` |
| R-2 | `bounded_json` parse of the document; `Clone`, `Drop`, `PartialEq`, writing of a parameter `JsonValue` | still recursive (inside the parser, and the writer's own `MAX_WRITE_DEPTH` = 128 guard), **bounded** by `MAX_JSON_DEPTH` = 12: an iterative pre-scan refuses deeper text before parsing. Parameters are scalars (round 5), so no parameter `Value` is ever nested, and `check_limits` refuses a programmatic one that is | `cwe674_module_cycles_and_json_nesting_on_a_64k_stack`; `cwe674_programmatic_deep_parameter_values_*` |
| R-3 | `post_order`, summary building, cycle search | iterative (explicit stack, Kahn, worklists) | `cwe674_depth_over_the_limit_is_a_clean_error_on_a_64k_stack` (validate at depth 5000) |
| R-4 | `recursive_modules` | iterative Tarjan | `cwe674_module_cycles_and_json_nesting_on_a_64k_stack` |
| R-5 | `json_depth_exceeds` | iterative | as R-2 |

Residual, stated plainly: (1) memory at the limits is large though bounded:
roughly 24 bytes per live flat bit in `flatten` and up to about 30 bytes per
node plus 8 bytes per edge in one module's analysis (hundreds of MB at
`MAX_FLAT_BITS` / `MAX_EDGES`); callers that need less should lower their own
input cap. (2) Peak native stack was measured only for the documented
64 KiB debug-build cases above, not proved. (3) A `Netlist` built by the
caller and handed to `to_json`, `Clone` or `Drop` without passing `validate`
or `flatten` is not covered by the parameter-shape check (`to_json` of such a netlist is bounded only by its in-memory size).

## Worst case at the limits

Acceptance bar: in a release build the worst case of every public operation at
the default limits takes at most about 2 s and 256 MB peak heap. Reproduce with
`cargo run --release --example worst_case` (counting global allocator; also
pinned by `tests/hostile_memory.rs`, bound 256 MB). "Peak RSS" is Linux `VmHWM` read from `/proc/self/status` after resetting it (`n/a` elsewhere); it also includes the live input netlist and memory the process has not returned to the OS, so it is an upper bound. The counting allocator cannot see malloc chunk rounding, which is why both columns are shown. The `from_json` rows above are each measured in a fresh process (`tests/hostile_json_memory.rs`, one shape per run); their RSS includes about 60 MB of test-harness baseline (a refused document with 0 MB of heap still shows 61-65 MB), and freed tree memory stays resident, so only the first measurement in a process is an RSS bound.

| Operation | Shape | Time | Peak heap (counted) | Peak RSS | Result |
|---|---|---|---|---|---|
| from_json | 4194147 B document of 41635 instances | 0.03 s | 24 MB | 37 MB | ok |
| from_json | document over `MAX_JSON_BYTES` | 0.00 s | 0 MB | 45 MB | refused |
| from_json | 4171747 B document of 3-pin instances (261,006 containers, the densest real shape) | n/a | 64 MB | n/a | ok |
| from_json | 4 MiB of `"x":[[[[[[[[[[0]]]]]]]]]]` members, depth 12 (before the container limit: 222 MB heap, 257 MB RSS) | n/a | 0 MB | 65 MB | refused |
| from_json | 4 MiB of `[]` / `{}` / `{"a":0}` array elements (before: 67 / 67 / 138 MB heap, 106 / 106 / 174 MB RSS) | n/a | 0 MB | 61 MB | refused |
| from_json | 4 MiB of junk nested arrays under `modules` (before: 243 MB heap, 284 MB RSS) | n/a | 0 MB | 65 MB | refused |
| from_json | 4 MiB flat `[0,0,...]`, `["","",...]` or `{"":0,...}` (unchanged by the limit) | n/a | 67 / 67 / 58 MB | 137 / 106 / 112 MB | ok |
| from_json | exactly 500,000 containers: 499,997 `{"a":0}` (4.0 MB) / `[0]` (2.0 MB), at the cap (not the worst: an over-allocating shape reaches about 166 MB) | n/a | 132 / 80 MB | 169 / 101 MB | ok |
| from_json | 4 MiB of `[` (nesting) | 0.00 s | 0 MB | 50 MB | refused |
| from_json | 93449 ports of width 4096 (bit limit) | 0.01 s | 5 MB | 61 MB | refused |
| validate | R3: 60000 output ports x 30000 bare instances | 0.04 s | 17 MB | 38 MB | 101 errors |
| validate | R3: 200000 output ports x 100000 bare instances | 0.16 s | 45 MB | 92 MB | 101 errors |
| validate | summary scan: 3500 long-named in/out ports (4 MiB of JSON) | 0.02 s | 5 MB | 49 MB | |
| to_json | the same netlist | 0.00 s | 6 MB | 49 MB | |
| validate | 160k-pair summary, 20000 bare instances | 0.01 s | 5 MB | 49 MB | 101 errors, 0 warnings |
| validate | 160k-pair summary, 20000 output only instances | 0.01 s | 2 MB | 53 MB | 103 errors, 0 warnings |
| validate | 160k-pair summary, 20000 input only instances | 0.05 s | 5 MB | 54 MB | 0 errors, 0 warnings |
| validate | 160k-pair summary, 60 fully connected instances | 0.00 s | 13 MB | 54 MB | 0 errors, 1 warnings |
| validate | 100000 cells in one module, 25 drivers per net | 0.08 s | 2 MB | 77 MB | 101 errors |
| validate | 999 424 declared bits (limit 1 000 000), no cells | 0.01 s | 20 MB | 77 MB | |
| validate | 100 000 cells forming 4096-node cycles and multi-driver bits | 0.07 s | 2 MB | 78 MB | 102 errors |
| flatten | 99 000 cells, 99 x 1000-cell leaf (cells ~ limit) | 0.10 s | 57 MB | 86 MB | |
| to_json | the flattened 99 000-cell netlist (12336330 B) | 0.03 s | 17 MB | 98 MB | |
| validate | the flattened 99 000-cell netlist | 0.07 s | 4 MB | 99 MB | |
| flatten | 100000 width-1 nets x 80 instances | 0.59 s | 83 MB | 144 MB | limit error |
| flatten | 20000 width-1 nets x 20 instances | 0.34 s | 40 MB | 99 MB | ok |
| flatten | 4096-bit net x 300 instances (bit budget) | 0.00 s | 0 MB | 99 MB | limit error |
| flatten | 64 levels x 2 children x 4096-bit port (work budget) | 0.02 s | 6 MB | 99 MB | limit error |
| flatten | 60 levels of 250-byte names, 20k user instances at the bottom | 0.00 s | 1 MB | 99 MB | limit error |
| flatten | 64 params x 256 B key+value per leaf x 1000 instances | 0.01 s | 40 MB | 99 MB | ok |
| to_json | the flattened parameter netlist | 0.03 s | 34 MB | 132 MB | 33219005 B |
| flatten | 64 params x 256 B key+value per leaf x 3000 instances | 0.04 s | 119 MB | 129 MB | limit error |
| from_json | 970569 B of small parameters, 100k total | 0.01 s | 12 MB | 129 MB | ok |
| flatten | 15 one-byte params x 6600 DFF_RS cells x 30 copies | 0.17 s | 78 MB | 149 MB | limit error |
| flatten | 29 one-byte params x 1 DFF_RS cells x 45000 copies | 0.14 s | 82 MB | 154 MB | limit error |
| flatten | 63 levels x 256-byte instance names, 8100 CONST_0 cells, distinct names | 0.09 s | 134 MB | 140 MB | limit error |
| flatten | 63 levels x 256-byte instance names, 8100 CONST_0 cells, paired names | 0.08 s | 135 MB | 140 MB | limit error |
| flatten | 63 levels x 256-byte instance names, 8200 CONST_0 cells, distinct names | 0.09 s | 134 MB | 141 MB | limit error |
| flatten | 256-byte parent net into 99 DFF_RS cells (256-byte names) x 850 copies | 0.18 s | 116 MB | 136 MB | limit error |
| flatten | 256-byte parent net into 850 DFF_RS cells (256-byte names) x 99 copies | 0.17 s | 116 MB | 137 MB | limit error |
| from_json | 3890184 B: 360000 empty modules + 0-instance junk module | 0.01 s | 1 MB | 137 MB | refused |
| from_json | 3893607 B: 229400 empty modules + 60000-instance junk module | 0.01 s | 1 MB | 137 MB | refused |
| from_json | 35816 B: 4000 empty modules + 0-instance junk module | 0.00 s | 1 MB | 137 MB | ok |
| validate | 35816 B: 4000 empty modules + 0-instance junk module | 0.00 s | 1 MB | 137 MB | 0 errors |
| flatten | 35816 B: 4000 empty modules + 0-instance junk module | 0.00 s | 1 MB | 137 MB | ok |
| from_json | 1475839 B: 4000 empty modules + 60000-instance junk module | 0.01 s | 11 MB | 137 MB | ok |
| validate | 1475839 B: 4000 empty modules + 60000-instance junk module | 0.02 s | 2 MB | 137 MB | 0 errors |
| flatten | 1475839 B: 4000 empty modules + 60000-instance junk module | 0.00 s | 1 MB | 137 MB | ok |

Capacity, observed: the byte budget (`MAX_FLAT_BYTES`), not `MAX_FLAT_CELLS`,
binds first for pin-heavy designs. With about 30-byte names the largest design
that flattens is about 90 000 four-pin MUX2 cells (95 000 hits the budget),
about 75 000 five-pin DFF_RS cells (80 000 does not) and about 99 500 three-pin
AND2 cells; a 50 000-cell four-pin design flattens in 0.17 s at 78 MB RSS
(`hostile_modules::observed_a_50k_cell_four_pin_design_*`). The largest planned
chip is well under 10 000 cells, so this is the intended roughly 10x margin.

## Known LOW findings

- `MAX_PARAMS_TOTAL` is checked after the whole document is parsed, not as each parameter arrives. Round-9 review measured the worst shape: about 11,000 instances with 57 one-character parameters each, 4 MiB of JSON. It peaks at 104 MB resident (about 25 times the JSON size) in 0.15 s, then is refused. That is within the 256 MB / 2 s bar. Counting parameters as they arrive, as is already done for modules, would remove it. Similarly, the 4,097th module's value is parsed before the module cap refuses it.
- `-0` is rejected anywhere in a document (it is a float spelling; the pre-scan refuses it so the integer reader never sees it as `0`). Numbers that are not plain `i64` (floats, exponents, big integers) are rejected as parameters (`numbers_that_are_not_plain_i64_fail_closed`). Stricter than the serde reader: an integer beyond `u64`, a bare `-0` or a lone surrogate escape is refused even inside an ignored unknown field, and a struct spelled as a JSON array is refused.
- `Debug` output and the raw public fields (`Netlist`, `Instance`, ...) are not
  sanitised: only `Display` of errors and validation messages escape control
  and invisible characters. A caller that logs `{:?}` of untrusted data or its
  raw names must escape them itself.
- Pre-charge clones: `flatten` charges the bytes of a built-in instance's copy
  just before cloning it, so one such clone (at most one instance's names,
  connections and 64 parameters) exists unbilled; it is bounded by the 4 MiB
  document.

- A hostile but in-limit document can still make `validate()` or `flatten()`
  spend close to a second (the 100k-nets x 80-instances shape): the budgets
  bound work and memory, not wall-clock to the millisecond.
- The charged memory model (128/24/64 bytes) is an estimate calibrated on this
  allocator; a different allocator or architecture may differ by a constant
  factor, which the 4x margin to the 256 MB bar absorbs.
- The unicode escape list is a denylist of known invisible characters; a newly
  assigned invisible code point is not escaped until added.

## Quality gates

| Gate | Status |
|---|---|
| `#![forbid(unsafe_code)]` at the crate root | pass |
| `required_capabilities.json` (`capabilities: []`, pure library, no fs/env/time/randomness) | pass |
| Capability analyzer `--dir .`, `--check-module`, `--verify-cert effect_certificate.json` (in `BUILD` and `BUILD_windows`) | pass |
| Line coverage >= 95% | pass: 98.75% (1 757 lines, 22 missed; rustc LLVM instrumentation, see below) |
| Branch coverage >= 95% | pass: 98.03% (356 branches, 7 missed) |
| Seeded fuzz / hostile-input tests on `from_json`, `validate`, `flatten` | pass (`tests/hostile_fuzz.rs`; `HNL_FUZZ_ITERS` env var runs longer; 20 000 iterations per strategy soaked clean on the final code) |
| Integration round trip JSON -> validate -> flatten -> validate -> JSON | pass (`tests/test_integration.rs`) |
| clippy `-D warnings`, rustfmt | pass |
| Third-party runtime dependencies (VER31 F8: zero) | pass for this crate: the only dependency is the in-repo `coding_adventures_bounded_json` (no `serde`, no `serde_json`, not even as a dev-dependency); byte-stable output pinned by `tests/format_stability.rs` against golden files written by the serde-era code (the two `object_param` files were then hand-edited to replace their float parameters with integers, see the CHANGELOG) |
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

(`rustup component add llvm-tools` provides `llvm-profdata`/`llvm-cov`.) The 7
missed branches are defensive or need hundreds of millions of steps: the
multi-net pin guard in `flatten` (built-in pins are all 1 bit wide), the
whole-design edge budget running out (50M edges) and the whole-design step
budget running out (200M steps) in `build_graph`, the `None` arm of a summary
pair lookup that cannot fail by construction, and one monomorphisation of the
diagnostic sink's global-budget branch.
All 185 tests pass under this instrumentation too.
