# schedule-policy

Which waiting item goes next. Spec:
[`DQ03-schedule-policy.md`](../../../specs/DQ03-schedule-policy.md).

## Where it sits

Consulted by `durable-queue`; usable by anything with waiting work. Pure and
deterministic: no I/O, no clock, no dependencies, `no_std + alloc`.

## Usage

```rust
use schedule_policy::{
    Cost, Escalate, Filter, Aging, IndexConfig, ItemId, ItemOrder, Pick, Priority, ReadyIndex,
    Stage, WallSecs,
};

// Ten places per priority step; within a minute of the deadline, very urgent.
let policy = Escalate::new(&[Stage { lead_secs: 60, boost: 1000 }], Aging { bypass: 10 }).unwrap();
let config = IndexConfig { capacity: 100, cost_bounds: vec![Cost(5)], max_scan: 16 };
let mut ready = ReadyIndex::new(Box::new(policy), config).unwrap();
let item = |id, deadline: Option<u64>| ItemOrder {
    id: ItemId(id),
    priority: Priority(1),
    deadline: deadline.map(WallSecs),
    cost: Cost(1),
};
ready.insert(item(1, None), WallSecs(0)).unwrap();
ready.insert(item(2, Some(100)), WallSecs(0)).unwrap();
assert_eq!(ready.first(WallSecs(0), &Filter::ALL), Pick::Item(ItemId(1)));
assert_eq!(ready.first(WallSecs(50), &Filter::ALL), Pick::Item(ItemId(2)));
```

## Policies and starvation

| Policy | Order | Can an item wait for ever? |
|---|---|---|
| `Fifo` | arrival | no |
| `StrictPriority` | priority | **yes**, lower priorities |
| `Aging { bypass }` | `id - priority * bypass` | no: at most `65,535 * bypass` overtakes |
| `EarliestDeadline` | deadline | yes, items without one |
| `ValueDensity { scale }` | priority per unit of cost | yes, large low-value items |
| `DueWindow { window_secs }` | due within the window or overdue: by deadline, then priority; the rest by priority | yes, low priority without a deadline |
| `Escalate<P>` | `P` with priority raised near the deadline | as `P` |

A budget in `Filter` gives a greedy fill, which is not an optimal packing.

A filter can also make an item wait. Sizing `max_scan` and the cost buckets:

| Item waits behind | Can it wait for ever? | What to do |
|---|---|---|
| over-budget items, its whole bucket within the budget | no | nothing |
| `max_scan` over-budget items, in the bucket the budget cuts through | yes | make the budgets you use bucket limits (then no bucket is cut), or set `max_scan` above the number of dearer items that bucket can hold |
| `max_scan` items that `accept` refuses | yes | set `max_scan` to **more than** the number of items `accept` can refuse at once (refusals never exceed `capacity`), or remove them |

Stacked `Escalate` wrappers add their chains: all layers and the inner policy
must change at most 16 times per item (`MAX_TRANSITIONS`), or the index stops
re-ranking it. `check_laws` reports such a stack.

## Cost

`insert`, `update`, `remove` are `O(log n)`; `first` is `O(B log n)` without a
filter (`B <= 17` cost buckets), **not counting pending re-rankings**: each is
`O(log n)` and, after a clock jump, up to `capacity` of them fall due in one
call (`advance` spreads them). With a filter it passes over at most `max_scan`
items that `accept` refuses, and at most `max_scan` over-budget ones. With
`max_scan = 0` it can still examine one of each kind: up to one over-budget item
and one other (refused, or the answer).

## Properties

| ID | Property | Mutant it rejects |
|---|---|---|
| SP-P1 | `first` returns a present item that passes the filter | `remove` leaves it in the order |
| SP-P2 | unless scan limited, the least `(rank, id)` among eligible items, less what the cut bucket leaves out (against a full sort) | due items not re-ranked |
| SP-P3 | after `update` the item is in exactly one place | old entry left behind |
| SP-P4 | equal rank is first come, first served | tie by insertion into the set |
| SP-P5 | `Aging` overtaking stays within the bound | rank uses arrival in the index |
| SP-P6 | `Escalate` urgency never falls | first stage wins, not the latest |
| SP-P7 | a backwards clock changes nothing | no high-water mark |
| SP-P8 | order depends only on items and time | rank depends on history |
| SP-P9 | work per call is bounded | linear scan past the buckets |
| SP-P10 | the provided policies keep the laws | `changes_at` one second late |

## Faults

There is no medium; the faults are time faults.

| Fault | Handling | Test |
|---|---|---|
| clock jumps backwards | ignored (high-water mark) | SP-P7 |
| clock jumps forwards | escalates early; `advance` spreads the work | `advance_works_in_batches` |
| clock stuck at zero | no escalation unless a deadline is within a lead of zero | `tests/hostile.rs` |
| policy changes for ever | re-armed at most 16 times per item | `a_law_breaking_policy_costs_bounded_work` |
| policy promises a change in the past | not armed | same |
| policy panics in `insert` or `update` | the caller gets the panic; nothing is added or lost | `tests/fault_matrix.rs` |
| policy panics in a re-ranking | tried once more; if it panics again the item goes behind all others and is named by `stuck()` until `update` or `remove` | same |
| `accept` filter panics | the caller gets the panic; nothing changes | same |

## Evidence

Nothing here is proved: the index is `not-yet-provable` (model-tested); the
`Aging` bound and `Escalate` monotonicity are proof candidates.

- SP-P1 to P10: `src/property_tests.rs` (E3, fixed seed, each with its mutant).
- `tests/exhaustive.rs`: every small set of items under every provided policy,
  and every short operation sequence, against a full sort.
- E4 (`tests/fuzz_targets.rs`): byte-decoded operation, time and policy
  sequences against a sort-everything model, 500,000 cases in release.
- `tests/hostile.rs`: extreme numbers, zero and maximum limits, bad
  configurations.

## Weakness matrix

One row per class of `weakness-registry-v2.json` (VER15, VER15a), Rust.

* **excluded**: cannot happen by construction, for this crate's own code. The
  analyzer does not analyze dependencies (VER08a G-1); in-repo exclusions are
  not inherited here.
* **tested**: applies; attack-pattern tests, fuzzing and a written argument.
  This is **not** the registry's proof floor: no machine proof exists, so under
  VER15 section 4 each such row is an unapproved exemption, not `discharged`.
* **gap**: applies and is not dealt with here.

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 416 | Use After Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 787 | Out-of-bounds Write | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 125 | Out-of-bounds Read | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 415 | Double Free | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 476 | NULL Pointer Dereference | excluded | `#![forbid(unsafe_code)]`; analyzer: unsafe, ffi, foreign linkage, inline asm absent |
| 190 | Integer Overflow to Buffer Boundary | tested | ranks: `u16 * u32` fits `i64` and ids saturate (`extreme_numbers_neither_panic_nor_wrap`). No proof |
| 78 | OS Command Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 89 | SQL Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 22 | Path Traversal | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 79 | Cross-Site Scripting (XSS) | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 94 | Code Injection / Eval | excluded | Rust has no eval; no dynamic loading (analyzer) |
| 116 | Improper Output Encoding | excluded | no output in any language is produced |
| 117 | Log Injection | excluded | `required_capabilities.json` is empty; effect certificate has no declared effects |
| 400 | Uncontrolled Resource Consumption | tested | at most `capacity` items and 17 cost buckets; `first` passes over at most `max_scan` refused and `max_scan` over-budget items; configuration refused otherwise |
| 409 | Decompression Bomb | excluded | nothing is decompressed |
| 674 | Uncontrolled Recursion | tested | `Escalate<Escalate<_>>` recurses once per type layer written by the caller, not per input |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded | no regular expressions |
| 407 | Inefficient Algorithmic Complexity | tested | ordered sets: `O(log n)` per change (source review, not measured) |
| 208 | Observable Timing Discrepancy | excluded | no secret operands: nothing the crate compares is a secret |
| 330 | Use of Insufficiently Random Values | excluded | no cryptography, keys or random numbers in the crate |
| 327 | Use of Broken or Risky Cryptographic Algorithm | excluded | no cryptography, keys or random numbers in the crate |
| 326 | Inadequate Encryption Strength | excluded | no cryptography, keys or random numbers in the crate |
| 362 | Concurrent Execution Race Condition | excluded | no threads; `&mut` gives one user at a time |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | excluded | no shared external resource is checked and then used |
| 502 | Deserialization of Untrusted Data | excluded | nothing is deserialized |
| 1321 | Prototype Pollution | excluded | Rust has no prototype chain |
| 20 | Improper Input Validation | tested | bad configurations and stages are refused (`bad_configurations_are_refused`, `limits_of_zero_and_the_id_bound`) |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded | static types, no `unsafe`, `transmute` or downcasting |
| 704 | Incorrect Type Conversion or Cast | tested | `try_from` with saturation; lengths widen to `u64` |

Classes outside the registry, asked for as well:

| CWE | Class | Status | Evidence or argument |
|---|---|---|---|
| 129 | Improper validation of array index | tested | bucket index is computed from validated bounds; fuzz against a full sort |
| 248 | Uncaught exception / reachable panic (and 617) | tested | fuzz and hostile tests; no proof |
| 252 | Unchecked return value | tested | results are typed; clippy `-D warnings` |
| 345 | Insufficient verification of data authenticity (storage, peer) | excluded | reads no storage and no peer |
| 835 | Loop with unreachable exit | tested | loops run over finite collections or `max_scan` |

CWE-191 and 1284 are covered by rows 190 and 20, CWE-770 by row 400.
