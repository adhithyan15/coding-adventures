# Changelog

All notable changes to this package are documented here.

## [0.1.0] - Unreleased

### Security (LP-2, #21871)

- `parse_contract` and `parse_layout` (`document.rs`) build their
  `GrammarParser` with `.with_max_depth(DEFAULT_MAX_RULE_DEPTH)`. Their
  grammars are flat (rule depth <= 3), so no accepted input changes; the cap
  satisfies the parser crate's workspace audit that every frontend sets one.

### Changed (VER04y slice 2)

- `warrant::declaration_span` covers the two new `Declaration` variants (`machine`, `refines`). A `machine` or `refines` in a block is refused by the parser (W0814: the block header has no `profile machine`), so no declaration fact is ever produced for one; `tests/warrant.rs` pins it, and a unit test in `warrant.rs` reaches the two exhaustiveness arms of `declaration_span` with a hand-built declaration.

### Added (VOS-D189)

- `warrant::OpFact::exact_natural_pair` adds a checked, alias-resolved signature fact for the exact `(Out, Impl)` successor shape. The existing broad `Impl`-mentioning successor fields remain unchanged; wrong-slot, nested, wrapped, extra-state, reordered-state, and `inout` signatures remain outside the new classification.

### Added (VOS-D021a)

- `warrant::example_calls(text, ops)` walks parsed example expressions and returns their direct bound-operation calls, allowing targeted sabotage plans to bind an example to the exact operation it exercises.

### Added (VOS-D165)

- `warrant::document_module(text)` returns the module name from the parsed Warrant header, so generators can build exact positive TAP ids from document metadata instead of inferring a module name from a crate or path.

### Fixed (VOS-039c security review, round 2)

- `Analysis::ops` judges "mentions `Impl`" on the RESOLVED type: `mentions_impl` (the literal name `Impl`) is gone, replaced by `coding_adventures_warrant_grammar::evidence::type_mentions`, the generator's own alias resolution, so `model State = Impl`, a chain of aliases, an alias of `Option<Impl>` or `Result<.., E>` and a record with such a field all count.  An unresolvable type counts as a state.  Tests in `tests/warrant.rs`: alias on both sides, one side, a chain, composites, a record field, and an alias of a non-state.

### Added (VOS-039c security review)

- `Analysis::ops` (`OpFact`: name, whether the return type mentions `Impl`, how many parameters do, whether an `inout` one does) and `Analysis::impl_last_field_type`, from the parsed tree.  `vos-link` CC11 derives the state-to-state operations and checks the oracle's type from them, not from the optional `ret=`/`args=` of the bindings.

### Changed (VOS-039c)

- `tests/warrant.rs`: the `any` block of the real scheduler contract has ten claims (was three) and the seven new obligations are pinned with their `claim_sha256` (computed by `tests/claim_sha256_reference.py`, the independent implementation, not by this crate).  No source change.

### Added (VOS-039b-2b)

- `warrant::bound_facts(text)`: the `op` names and every `bound` row (`op`, metric, bound) of a document, read
  from the parsed tree.  A bound is `Some` only for an integer literal; anything else is `None`, so a caller
  that compares it with a ceiling fails closed.  `BoundFact`, `BoundFacts`.  `vos-link check-component` CC09.
- `publish = false` in `Cargo.toml` (VOS-D104).

### Added (VOS-039b-1)

- `warrant::declarations_of_block(block)`: the top-level declarations of a block (kind, name, byte span IN
  THE BLOCK, whether a model has a body), by the Warrant parser.  `vos-link check-contract` replaces a model
  of the contract block by a mutant's declaration by span; a block whose normalised text differs from its
  bytes is refused, since a span would not index it.  `DeclKind`, `DeclFact`.
- A test that `claim_calls` finds `cfg_N()` (a call with no arguments), which `check-contract`'s "each config
  key is called by a lemma" rule rests on.

### Added (VOS-039a)

- `warrant::declared_names(text)`: the claim and example names of a document, parsed only.  `vos-link check-component` binds the evidence manifest and the sabotage plan to them.
- `warrant::claim_calls(text, ops)`: which bound operations each claim's parsed body calls (an AST walk; a model body is not followed, VOS-D108).  `vos-link` requires every such claim to be attacked by a sabotage entry.

### Added (VOS-012b0, VOS-D061)

- `Tier` gains a fifth member, `Representation`, sorted between `policy` and `safety` (VOS02 2.7):
  `Tier::ALL` has five entries, a `tier representation` row parses, `MAX_TIER_ROWS` is 5, and the
  document marker order message names it.  The eight claims of the real
  `obligations-representation.part` (`insert_rep_lo/hi`, `remove_rep_lo/hi` range over every thread id) are pinned in `tests/warrant.rs` with digests produced by
  `tests/claim_sha256_reference.py` (24 pins now).

### Changed (VOS-D081)

- `tests/warrant.rs`: the real-block test expects five safety claims and pins `safety_init`
  (`df7b6df1...`). It also repairs the pin of `dispatch_covers_run` (`fc7eb1b7...`), stale since
  the VOS-D079 change of the `any` block (the test had not been run in that PR).

### Changed (VOS-011 PR)

- Doc comments only: the contract package's non-embedded `warrant/lemmas.part` (VOS02 R1.4) is
  admitted by the same `admit_part`.

### Changed (security review round 1)

- The cone of `build` is a **taint walk**: a mention of the abstract state does not count as an operand of `and`/`bit_and`/`*` with a literal false or zero, in `x - x` or `bit_xor(x, x)`, or as an argument to a model that ignores it (`Taint`, `build_shape`).
- `claim_sha256` hashes each token's raw source slice (a literal keeps its prefix and quotes); digests of words, symbols and numbers are unchanged.  All 15 obligation digests are pinned, with `tests/claim_sha256_reference.py` (independent, stdlib Python) as the cross-check.
- Dev-dependency on `vos-sched-contract` so contract edits select these tests; time test is a 4n/n ratio.

### Added

- VOS-033: the pure half of the VOS document tooling (VOS02 sections 2.3, 2.5, 6.8, 10.1).
  - `contract`: `parse_contract` for `contract.vos` over the new `vos_contract` grammar
    pair; caps (64 KiB, 1,024-byte lines, 64 config rows, 1,024 ceiling rows, 4 tiers),
    word classes (`IDENT`, `OPNAME`, `KEY`), `u64` range, sorted and unique rows,
    version 1, and the canonical re-emit comparison; `Contract::emit` and `digest`.
  - `part`: `admit_part` (1 MiB, 4,096-byte lines, ASCII, only LF as a control byte, no
    marker anywhere in a line) with the marker token grammar, so the writer and the reader
    agree on what a marker is.
  - `document`: `assemble` (the generated document of VOS02 R2, with the `assume none`
    trailer) and `parse_layout` over the new `vos_document` grammar pair (marker order,
    each marker once, tiers sorted and unique, digests recorded and recomputed).
  - `warrant`: `analyze_document` and `claims_of_block` over `warrant-grammar`: every
    claim with its `claim_sha256` (VER29 5.3 definition, golden digest pinned), the
    `assume` rows, `bound` declarations, the field count of `Impl` and the shape of
    `build` for the structural cone rule of VOS02 R6.
  - `digest`, `caps`, `grammar`.
- Tests: 4 suites, about 50 tests; line coverage above 95%.
- `vos.toml` (class P), `required_capabilities.json` (empty), BUILD and BUILD_windows.
