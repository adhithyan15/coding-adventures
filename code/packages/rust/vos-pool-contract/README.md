# vos-pool-contract

The **fixed-id pool interface contract** for the verified OS program
(VOS-C01c, [VOS11](../../../specs/VOS11-pool-contract.md)). It owns a Rust
trait for pool implementations and Warrant text that defines conformance. This
crate contains no allocator implementation.

## What the interface tracks

A pool tracks which identifiers in `0..B` are free. It does not inspect the
resource named by an identifier, so the same contract serves frame numbers,
ASIDs, block indices, and message-buffer slots.

```text
  init()             -> State          every id is free
  alloc(s)           -> (Alloc, State)  one free id leaves the set, or Empty
  free(s, id)        -> (Free, State)   return a valid allocated id
```

The enums make all cases explicit. `alloc` returns `Empty` exactly when no id
is free. `free` reports `Freed`, `Unchanged`, or `OutOfRange`, and leaves the
state unchanged for the latter two results.

## Tiers

- **Safety:** any free id may be chosen; the pool changes only that id.
- **Policy:** choose the lowest-numbered free id.
- **Canonical:** use the unique bitmap for each abstract free set.
- **Any:** a private full-byte oracle chooses an available id; otherwise
  `alloc` falls back to the lowest available id. An empty set returns `Empty`.

The contract is pinned to shape `B = 8`. `B` is a fixed shape constant, not a
runtime configuration. A second width requires separate evidence and is not
claimed here. Freelist representations are explicitly unscheduled.

## Layout and checks

| Path | Purpose |
|---|---|
| `src/lib.rs` | `Pool`, `Alloc`, `Free`; `no_std`, no dependencies, no unsafe code |
| `contract.vos` | The four tiers, fixed `B = 8`, and operation ceilings |
| `warrant/contract.part` | The abstract free set and total operations |
| `warrant/lemmas.part` | Compact model lemmas evaluated over their full binder domains |
| `warrant/mutants/` | One falsifying model per lemma |
| `warrant/obligations-*.part` | Safety, policy, canonical, and any-tier obligations |
| `warrant/lemmas.table` | Generated counts from `vos-link gen-contract` |
| `BUILD`, `BUILD_windows` | Generated checks from `vos-link gen-build` |

Run `cargo test -p vos-pool-contract` from `code/packages/rust`. The package
BUILD also runs the VOS shape check, capability check, generic contract check,
and contract metadata check.

`check-contract` evaluates the model lemmas and mutants; it does not prove a
Rust implementation or compiled code. The any-tier obligations include a
full-byte `alpha_build_with_oracle` check and 64 free-preservation claims with a
maximum binder product of 262,144 each, for 16,777,216 triples total. Those are
arithmetic counts until C01a runs the generated implementation evidence. No
SAT or X3 evidence is claimed by this crate.

## Next components

`vos-pool-bitmap` (VOS-C01i) and `vos-pool-any` (VOS-C01a) are separate
packages. `pool-freelist` and generation-handle ownership remain future work.
