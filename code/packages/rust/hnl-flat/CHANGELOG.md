# Changelog

All notable changes to the `hnl-flat` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - slice 2 (issue #21039)

### Added
- Cargo feature `hnl` (off by default; the default build still depends only on the in-repo sha256). It adds the optional dependency `gate-netlist-format` and the module `convert`.
- `from_netlist(&Netlist)` and `from_netlist_with(&Netlist, &Limits)`: spec 5.1 steps 1-9 (flatten and validate, port order, constants to ids 0 and 1, flops sorted bytewise by flattened name, Kahn cell order with the smallest name first, one symbol per flop, names never rewritten, no optimisation, no recursion). Each step-8 refusal is a distinct `ConvertError` variant; names in errors are escaped and capped at 32 bytes.
- `to_netlist(&FlatNetlist) -> Result<Netlist, ConvertError>`: spec 5.2, one module, ports keep name and order, generated nets `hnlf_<id>`.
- `ConvertError`, `NameKind`, `NameProblem`.
- `sort::sorted_indices` (crate-private, non-recursive merge sort), now also used by `first_duplicate`.
- Tests (`--features hnl`): `convert_golden` (the spec example, byte-exact), `convert_lockstep` (spec 5.3 against `hardware-vm`'s `HnlSimulator`), `convert_determinism`, `convert_hostile` (one test per refusal), `convert_fuzz` (seeded structured fuzzer, no `rand`), and unit tests in `from_netlist.rs`. 80 more tests than 0.1.x with the feature on. Coverage of the new code: 99.12% lines, 97.06% branches.
- `examples/worst_case.rs`: `convert_max`, `convert_long_names`, `convert_wide` (with `--features hnl`).
- `BUILD` and `BUILD_windows` run the tests without and with `--features hnl`.
- README: conversions section, audit table for `src/convert/`, conversion rows of the worst-case table. Spec: sections 5.1 and 5.2 updated (see Changed).

### Security review fixes
- `from_netlist` now runs the hierarchical `validate()` before `flatten()` (an invalid hierarchy used to get an identity because `flatten()` resolves duplicate port names, an unconnected child input and a child driving its own input by accident). Consequence: unknown cell types, a missing top, dangling connections and recursion are `Invalid` (R1/R2/R3/R6/R7/R11) instead of `Flatten`.
- New `ConvertError::DuplicateDeclaration { module, name }`: a port or net name declared twice in a module (a net shadowing a port) is refused, in the top and in every module reachable from it, before `flatten()` erases the evidence; `Space::new` refuses it too (defence in depth).
- An `inout` port in any reachable submodule is refused (`InoutPort`), as spec 5.1 step 8 says; it was only checked on the top. The walk is iterative, each module visited once.
- Tests: one hostile test per probe (duplicate child ports, unconnected-and-driven child input, child driving its input, top and child net shadowing a port, child inout, escaped echo); `convert_hostile` now has 48 tests; with the feature 239 pass. Two existing tests changed variant (`Flatten` to `Invalid`) and one flatten-amplification design was made valid (two children drove one net). Coverage of the new code: 98.61% lines, 95.76% branches.
- Spec 5.1 step 1 now reads "validate the hierarchical netlist, flatten, validate the result".

### Changed
- Spec 5.2: `to_netlist` returns `Result<Netlist, ConvertError>` (it validates its input, refuses `hnlf_`-prefixed port names, and bounds its output by the HNL flatten limits).
- Spec 5.1 step 6: a flop whose Q pin is unconnected is refused (`FlopWithoutQNet`); it has no net name for its symbol. The spec now says so.
- Spec 5.1: determinism holds for distinct flattened instance names (when two paths flatten to one string, `flatten()` picks by declaration order); documented and pinned by a test.
- `tests/semantics.rs`: one empty-array assertion is typed (`[] as [bool; 0]`), because dev-dependencies put serde_json in the type graph.
- `effect_certificate.json` re-emitted for 0.2.0 (no capabilities).

## [Unreleased]

### Docs

- The crate docs link `write` as `` [`write()`] ``: rustdoc reported the bare
  link as ambiguous (a function and the `write!` macro) under `-D warnings`.

### Added
- `read_with_identity(bytes, &Limits)`: validates `bytes` and returns the netlist together with the `identity` of exactly those bytes, so a consumer cannot hash a different buffer than it parsed. Test: `observed_read_with_identity_hashes_exactly_the_validated_bytes`.
- `examples/worst_case.rs`: scenarios `ceiling_cells_names` (valid 67 MB file, 478 MB peak RSS) and `ceiling_flops_cells` (44 MB, 340 MB peak RSS).

### Changed
- `CellKind::eval` is now total: it returns `Option<bool>` and yields `None` when `ins.len() != self.arity()` instead of panicking. (Breaking for 0.1.0 callers of this public method; `Machine` is updated.) Tests cover the wrong-length cases.

- Breaking: `Machine::set_state`, `Machine::outputs` and `Machine::step` now return `Result<_, MachineError>`. They used to zero-fill short vectors and ignore extra bits, which could hide a caller's wiring mistake behind a false "agree" in a lock-step comparison. `set_state` requires `q.len() == F`; `outputs` and `step` require `u.len() == IB` exactly (`u[i]` is input id `2 + i`; the clock's entry must be present but is ignored). The length is checked before any state is touched, so a refused `step` leaves the state unchanged. New public type `MachineError { StateLength, InputLength }` (numbers only in its `Display`).

### Fixed
- README "Worst case at the limits": the ceilings can need about 0.5 GB RSS, not 202 MB; says plainly that the defaults are far inside the 256 MB / 2 s bar and that the counting allocator records requested sizes, not malloc chunks. The inconsistent 1,200,000 vs 700,000 symbol figures now use measured numbers.
- README consumer guidance: size per-input-id budgets from `max_bits`, not the file length.
- `src/error.rs` module doc: the backslash is escaped as `\\`, not `\xNN`.
- README quality-gate line: 99.82% lines (1,134), 99.55% branches (220), 100% functions.

## [0.1.0] - 2026-12-07

### Added
- Slice 1 of #21039: the HNLF canonical flat netlist format, as specified in `code/specs/hnl-flat-format.md` sections 1 to 4.
- `FlatNetlist` value model with field-wise `PartialEq`/`Eq`; `CellKind` and `FlopKind` tables (names, arities, functions).
- `Limits` with the default reader policy and the hard ceilings (`Limits::CEILING`); `Limits::new` and `Limits::validate` refuse any field above its ceiling, and `read`/`write` enforce it.
- `read(bytes, &Limits)`: every check of spec section 3 in the stated order (length, 352-byte header window, count/relation checks, the size-consistency inequality before allocation, one forward pass, post-`f` clock check, post-`c` state-independence check, `end` last, sort-based uniqueness with the "smallest later line" choice).
- `write(&FlatNetlist)`: re-validates every invariant at the hard ceilings (`FlatNetlist::validate`) and emits canonical bytes; refuses output above 64 MiB.
- `identity(bytes)`: `hnlf-sha256:<lowercase hex>` using the in-repo `coding_adventures_sha256`.
- `HnlfError`: line, byte offset, a closed `ErrorKind` enum, and at most 32 input bytes of the offending token escaped to printable ASCII.
- `Machine`: a small reference model of the spec 1.5 cycle semantics (`q_eff` table, asynchronous update, then rising edge).
- A non-recursive bottom-up merge sort for the uniqueness checks.
- Tests: spelling, structure, header lies (with a counting allocator), diagnostics, resources on a 64 KiB stack, semantics, writer refusals, a seeded byte-mutation fuzzer, a structured generator, a writer-vs-reader differential test, and release-only ceiling scale tests.
- `examples/worst_case.rs`: time, heap and peak RSS at the default limits and at the ceilings.
- README with the weakness matrix, the loop and allocation audit, the worst-case table and known LOW findings.
- `required_capabilities.json` (no capabilities), generated `src/capabilities.rs`, `effect_certificate.json`.

### Not included
- The `hnl` cargo feature, `from_netlist` and `to_netlist` (slice 2; they depend on an unmerged branch of `gate-netlist-format`).
