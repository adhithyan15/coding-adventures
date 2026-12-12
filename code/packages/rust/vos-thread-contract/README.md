# vos-thread-contract

The reduced T = 2 thread-table interface contract for the verified OS program
(VOS-C02c, [VOS12](../../../specs/VOS12-thread-table-contract.md)). This package
defines the Rust trait and Warrant model. It contains no production table or
kernel entry.

## Interface

```text
init(cfg)             -> State
create(s, id)         -> (Reply, State)
exit(s, id)           -> (Reply, State)
block(s, id)          -> (Reply, State)
unblock(s, id)        -> (Reply, State)
run(s, NoSlot|Slot(id))-> (Reply, State)
```

`T = 2` is the reduced shape. The `Config` input ranges over all eight Boolean
priority/tag settings. ID-bearing operations cover all 256 byte IDs; `run`
covers `NoSlot` plus every `Slot(u8)` value. Out-of-range and disallowed
transitions return explicit values and preserve the entire state.

The safety tier states the deterministic transition relation. The canonical
tier adds the `alpha`/`build` image and commuting laws. Contract-model lemmas and
their semantic mutants are checked by `vos-link check-contract`; they are not
evidence about an implementation. The exact raw binder maximum is 32,768
Bool/U8 assignments, below both the VOS04 component budget and the evaluator
limit.

## Files

| Path | Purpose |
|---|---|
| `src/lib.rs` | Public enums, `Config`, and `ThreadTable` trait |
| `contract.vos` | Safety/canonical tiers, fixed shape, and declared RV32 ceilings |
| `warrant/contract.part` | Abstract state, invariant, rank map, and total operations |
| `warrant/lemmas.part` | Independent full-domain model lemmas |
| `warrant/mutants/` | One semantic model mutation per lemma |
| `warrant/obligations-*.part` | Natural tuple-returning safety and canonical templates |
| `warrant/lemmas.table` | Generated lemma/mutant counts |
| `BUILD`, `BUILD_windows` | Generated package and contract checks |

The C02c package does not implement VOS-D068's shipped-shape host suite or
image monitor, a `thread-any`, or any scheduler/spine composition. C02i remains
responsible for the production table and Rule 5 access/step review; D021 and D005
remain gates for generated implementation evidence.
