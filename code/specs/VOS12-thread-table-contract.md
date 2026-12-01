# VOS12 -- The T = 2 Thread-Table Contract

**Status:** Draft for the C02c spec-first review. This is the reusable contract for
one reduced T = 2 thread-table instance. It does not specify a Rust production
implementation, a `thread-any`, a kernel entry, shipped shape, X2 result, or X3
proof.

**Layer:** Program model. It specializes the thread-table mechanism listed in
[VOS04](VOS04-component-catalogue.md) to the accepted reduced profile of
[VOS20](VOS20-thread-lifecycle-profile.md), using the contract anatomy of
[VOS01](VOS01-component-contract-model.md) and the instance/link rules of
[VOS02](VOS02-interface-contracts-and-profile-linking.md).

**Parent:** [VOS00](VOS00-verified-os-program.md), sections 4, 7, 8 and 9.

**Builds on:** VOS01 sections 1 to 4; VOS02 sections 2 to 4 and 10.1; VOS04
rules 4, 5, 8 and 10 and sections 5.4 to 5.6; VOS10 for the contract-package
conventions; VOS20 sections 0 to 5; VOS-D068's X1/X2 decision.

---

## 0. Decision and scope

The interface is a deterministic T = 2 thread-table leaf. Its contract describes
which two configured task slots are Free, Runnable, Blocked, or Running, and what
its lifecycle operations return. The abstract Running state identifies the
currently running task; there is no separate abstract `current` field. The
contract is fixed to this reduced shape, not generic over arbitrary table sizes.

The T = 2 static configuration has eight values:

```text
Config = (high0: Bool, tag0: Bool, tag1: Bool)
rank0  = if high0 then 1 else 0
rank1  = if high0 then 0 else 1
```

`high0 = false` is the identity map from ID to rank; `high0 = true` swaps the
ranks. Tags are two static partition descriptors. Lifecycle operations preserve
all three config values and do not consult the tags to change lifecycle
semantics. The contract claims range over all eight configurations, not just the
named first example in VOS20.

All byte IDs are covered. The `run` input is `RunTarget = NoSlot | Slot(U8)`;
there is no reserved byte sentinel. `NoSlot` is the idle selection and is a real
input value. `Slot(t)` preserves the VOS20 lifecycle semantics, including
out-of-range IDs 2 through 255. This model is static and has no pool; idle and
kernel execution remain outside the ordinary task table.

This specification defines a reduced X1 contract only. Under VOS-D068, X2
requires a separate shipped-shape host property/fuzz suite that invokes
production operations and a per-trap monitor for the shipped image, both joined
fail-closed with the X1 lane. No shipped shape is selected here. C02c does not
implement the join or monitor, and this specification makes no X2, liveness,
SAT/X3, compiled-code, or completed-kernel claim.

## 0.1 Rust contract face and tiers

The contract crate owns this closed Rust vocabulary and trait. The declaration
is normative; it does not implement the thread table.

```rust
#![no_std]
#![forbid(unsafe_code)]

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub high0: bool,
    pub tag0: bool,
    pub tag1: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Created(u8),
    Changed,
    Unchanged,
    OutOfRange,
    InvalidTransition,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RunTarget {
    NoSlot,
    Slot(u8),
}

pub trait ThreadTable {
    type State;
    const T: u8;

    fn init(cfg: Config) -> Self::State;
    fn create(s: Self::State, t: u8) -> (Reply, Self::State);
    fn exit(s: Self::State, t: u8) -> (Reply, Self::State);
    fn block(s: Self::State, t: u8) -> (Reply, Self::State);
    fn unblock(s: Self::State, t: u8) -> (Reply, Self::State);
    fn run(s: Self::State, target: RunTarget) -> (Reply, Self::State);
}
```

`T` is pinned to 2 for this contract instance (`config T 2` in `contract.vos`,
with the implementation's `T` associated constant pinned to the generated
`cfg_T()`); it is the shape, not one of the eight values of `Config`. The
Warrant `Config` record matches Rust's `init(cfg: Config)` signature. Its three
Boolean fields are bound separately in X1 lemmas and assembled as
`Config(high0, tag0, tag1)`; no three-scalar init operation is exported.
natural tuple-returning API is the Warrant
obligation vocabulary for this new contract: each subject law relates `.0` to
the expected `Reply` and the abstraction of `.1` to the expected successor. The
C02c package must check the new declarations and obligations in a declaration
context. This is a scoped check for VOS12; it does not remove VOS10's interim
projection vocabulary or claim a global D021 migration. D021's tool support
and this contract's explicit adopter migration remain separate work. C02i's
generated operation evidence is gated on both, plus D005's lemma-kind work.
C02c model lemmas may still be checked with `check-contract`; they are not
implementation evidence.

The `safety` tier is the deterministic total refinement promised to every
implementation. Shape A quantifies over every concrete state `s` satisfying
`inv_impl(s)` and requires `inv(alpha(s))`, exact reply equality with the
section 2 operation, the matching abstract successor, and concrete closure
`inv_impl(s')`. It is not restricted to states constructed by `build`. The
`canonical` tier adds `alpha` and `build`: for every abstract `m` satisfying
`inv(m)`, `build(m)` satisfies `inv_impl` and `alpha(build(m)) == m`. Its init
claim requires the concrete init state to equal `build(init_m(cfg))`; its
commuting claims require each operation from `build(m)` to return the contract
reply and land at `build` of the specified successor. It also requires
`build(alpha(s)) == s` for every concrete `s` satisfying `inv_impl(s)`, so an
invariant concrete representation has no unmodelled history. Safety applies to
all invariant concrete states; canonical init and commuting claims additionally
start from `build(m)` for legal `m`. All abstract binders retain the raw 128
values before the `inv(m)` guard, but `alpha(build(m))` and `build(m)`-invariant
claims are asserted only for legal abstract states. These are laws required of
a future canonical carrier, not claims that the VOS20 candidate encoding or any
implementation already satisfies them.
The contract declares only `safety` and `canonical`; it has no `any`, `policy`,
or `representation` tier.

## 1. Abstract state and invariant

```text
Life = Free | Runnable | Blocked | Running
ThreadState = (life0: Life, life1: Life, config: Config)
```

`inv(s)` means that no two slots are Running. There are 15 valid lifecycle pairs
(out of 16): nine pairs with neither slot Running, plus the six pairs with
exactly one slot Running. With all eight configs, the complete model has 120
invariant states out of 128 raw states.

The Warrant model is syntactically total over its finite record type, but the
public operation contract applies only to states satisfying `inv`. Malformed raw
snapshots are excluded by the private production-state boundary, not represented
by a new `InvalidState` result. The production implementation must establish its
representation invariant at initialization and preserve it on every legal step;
C02i must check those implementation obligations. This contract grants no public
raw-image constructor.

The concrete table candidate in VOS20 uses two named cells and a scalar private
current selector. A selected Runnable cell abstracts to Running; the other cell
abstracts to its stored Life. That encoding is only a candidate. This contract
does not prove its access count, frame, or Rule 5 R1 status.

## 2. Output vocabulary and total operations

```text
Reply = Created(U8) | Changed | Unchanged | OutOfRange | InvalidTransition
RunTarget = NoSlot | Slot(U8)
```

Every operation is a total deterministic function on invariant states and its
full input type. For every operation with a byte ID, check `t >= 2` first and
return `(OutOfRange, s)` with the entire state unchanged. A well-ranged but
disallowed transition returns `(InvalidTransition, s)` unchanged. The operation
rules below define all remaining cases.

| Operation | Success and error semantics |
|---|---|
| `init(cfg)` | Return both slots Free with exactly `cfg` retained. |
| `create(s, t)` | If in range and slot `t` is Free, set it Runnable and return `Created(t)`. Any other in-range life is invalid. |
| `exit(s, t)` | If in range and slot `t` is live (Runnable, Blocked, or Running), set it Free and return `Changed`; otherwise invalid. If Running, it ceases to be current. |
| `block(s, t)` | If in range and slot `t` is Runnable or Running, set it Blocked and return `Changed`; otherwise invalid. If Running, it ceases to be current. |
| `unblock(s, t)` | If in range and slot `t` is Blocked, set it Runnable and return `Changed`; otherwise invalid. |
| `run(s, NoSlot)` | If one slot is Running, change that slot to Runnable and return `Changed`. If neither is Running, return `Unchanged`. |
| `run(s, Slot(t))` | If `t >= 2`, return `OutOfRange` unchanged. If slot `t` is already Running, return `Unchanged`. If it is Runnable, set it Running; if the other slot was Running, set that slot Runnable; return `Changed`. Free or Blocked target is invalid and preserves the whole state, including any prior Running slot. |

No operation allocates a slot, chooses a task ID, changes priority/tag
configuration, performs a scheduler policy, accesses a wait queue, or runs a
kernel/idle context. `create`'s caller supplies a candidate slot. An entry that
blocks still has to update the wait structure required by VOS04 invariant I3;
that is a spine composition obligation, not a thread-table effect.

## 3. Contract laws

The package's subject obligations are deterministic refinement laws. For safety
shape A, each operation claim quantifies every concrete implementation state
`s` satisfying `inv_impl(s)`, requires `inv(alpha(s))`, and relates the
implementation's reply, abstract successor, and concrete successor invariant to
the contract operation for the complete input type. Canonical claims also
quantify legal `build(m)` states as specified in section 0.1. The error cases
are values, never panics.

The contract also requires the following independent model lemmas, evaluated by
`vos-link check-contract` over their complete finite domains, with one semantic
mutant per lemma. Lemmas are contract-model checks, not evidence about an
implementation and not a published strength label.

CK03 accepts only `Bool` and `U8` binders, not `Life`, `ThreadState`, or
`RunTarget` binders. Each state-bearing lemma binds four Boolean life bits and
three Boolean config bits, constructs each Life from the complete two-bit
encoding (`00 = Free`, `01 = Runnable`, `10 = Blocked`, `11 = Running`), and
then builds the state. Run is split into a NoSlot claim that calls
`run(s, NoSlot)` with no target binder and a Slot claim that calls
`run(s, Slot(t))` for every `t: U8`.
Together they cover NoSlot plus all 256 byte IDs without a filtered or sampled
257-constructor binder.

| Planned lemma | Independent assertion over its complete binder | One planned semantic mutant |
|---|---|---|
| `inv_at_most_one_running` | `inv` is true exactly when the two life fields are not both Running; raw domain 128. | `inv_accepts_two_running`: replace `inv` with `true`. |
| `config_rank_mapping` | Both rank formulas are correct for each `high0` value. | `rank0_wrong_high0_arm`: swap the `rank0` arms. |
| `state_encoding_matches_truth_table` | From all four life bits and three config bits, `thread_of` equals a direct literal `Thread` with Free/Runnable/Blocked/Running truth-table results and all config fields preserved. | `life_of_maps_free_to_runnable`: map `00` to Runnable. |
| `config_tag_mapping` | Both state descriptor tags equal their config inputs for all eight configs. | `tag1_reads_tag0`: map tag 1 from tag 0. |
| `init_is_free_with_config` | For every config, both cells are Free, the config is exact, and `inv` holds. | `init_sets_slot0_runnable`. |
| `create_total_semantics` | Every state/byte input yields the specified range, transition, and reply. | `create_returns_changed`: return Changed instead of Created(t) on success. |
| `create_direct_frame` | Create changes only the addressed cell and preserves all config fields, including on errors. | `create_changes_other_slot`. |
| `exit_total_semantics` | Every state/byte input yields the specified range, transition, and reply. | `exit_keeps_running`: a Running target remains Running. |
| `exit_direct_frame` | Exit preserves the unaddressed cell and all config fields, including on errors. | `exit_clears_other_slot`. |
| `block_total_semantics` | Every state/byte input yields the specified range, transition, and reply. | `block_keeps_current`: blocking a Running target leaves it Running. |
| `block_direct_frame` | Block preserves the unaddressed cell and every config field, including on errors. | `block_changes_other_slot`. |
| `unblock_total_semantics` | Every state/byte input yields the specified range, transition, and reply. | `unblock_accepts_free`. |
| `unblock_direct_frame` | Unblock preserves the unaddressed cell and every config field, including on errors. | `unblock_changes_other_slot`. |
| `run_no_slot_semantics` | NoSlot demotes the Running cell with Changed, or is Unchanged when none runs. | `run_no_slot_keeps_current`. |
| `run_no_slot_direct_frame` | NoSlot preserves config and any cell other than the prior Running cell. | `run_no_slot_changes_nonrunning`. |
| `run_slot_total_semantics` | All 256 IDs: same Running unchanged; Runnable promotes and demotes any prior Running; Free/Blocked invalid; 2..255 out-of-range. | `run_slot_leaves_old_current`: promote the target without demoting the prior Running cell. |
| `run_slot_direct_frame` | Assert config preservation for every branch, and full-state preservation for errors and Unchanged. The paired total-semantics lemma directly asserts both cell values on every branch. | `run_slot_error_clears_current`. |
| `closure_all_operations` | Init and every operation from every invariant state/input produce an invariant state. For run, check both `run(s, NoSlot)` and `run(s, Slot(t))` for every U8 binder value. | `create_makes_two_running`. |

The listed mapping is the planned exact 18-lemma inventory and one planned
semantic mutant per lemma; the package's committed inventory and generated table
will name and check each control. No additional example mutant in VOS20 or this
table is an extra required control. The exact count must remain at or below 64
lemmas. When future external negative controls filter Warrant claims, each
command must target exactly its named claim; substring matches that include a
sibling claim do not count as that claim's control.

For `state_encoding_matches_truth_table`, the expected record must use the
explicit bit-pair truth table directly; it must not call `life_of` or
`thread_of`. This law establishes that the Bool binder product reaches all four
Life values in both slots before the invariant guard is applied.

Expected-state formulas in these lemmas must be written independently of the
contract transition helper under test. In particular, direct field/frame laws
must not compute their expected record by calling the same `put`, `step`,
`abs_*`, or successor helper used by the transition definition. Error implications
must derive their preconditions from the input state and operation input, not
from the actual output; success and error branches remain covered over the full
binder domain. Each named mutant must change the named semantic behavior in the
contract model, and the corresponding independent lemma must fail on it. Merely
replacing a claim body with `false` does not count. Faults that only perturb a
generated adapter are not substitutes for these semantic mutants.

## 4. Enumeration budget and evidence boundary

The model binders use seven Boolean inputs to construct the two Life fields and
all three Boolean config values. Slot operations bind every byte ID. No claim
binds `Life`, `ThreadState`, `Config`, or `RunTarget` directly; the abstract
operation input domain still has 257 `RunTarget` values, represented by separate
NoSlot and Slot(U8) claims. The largest raw per-claim products accepted by CK03
are:

| Claim binder | Raw product | Invariant-state candidates |
|---|---:|---:|
| Seven Boolean state inputs × U8 | 32,768 | 30,720 |
| Seven Boolean state inputs (NoSlot or state-only law) | 128 | 120 |
| Three Boolean config inputs (initialization) | 8 | 8 |

The maximum raw binder assignment count is 32,768, below VOS04's 262,144-case
component budget and the general 400,000-case evaluator limit. A hypothetical
single `ThreadState × RunTarget` union would have 32,896 raw values, but CK03
does not admit that datatype binder and no claim uses it. These counts are
arithmetic for the proposed model, not executed evidence. Claims use implications
for legal-state and branch preconditions rather than binder filters, so invalid
states and out-of-range inputs do not disappear from enumeration. No sampling, partition
omission, or demotion is allowed.

Declared operation ceilings are RV32 bounds from the contract, not measured
native instruction counts or a proved image bound. The C02c package may check its
model, claim budget and mutants, but it cannot call its semantic lemmas X1
implementation evidence. The implementation's X1 evidence is separate. X2/X3
and image claims remain as in VOS01 section 4.1 and VOS04 rule 8.

## 5. Deferred work

* **C02i:** an encapsulated table implementation, full alpha/build coverage,
  `inv_impl`, init/step refinement, direct frames, operation closures, and
  actual R1/access/step/compiler-lowering review. No `valid()` full-table scan
  may be treated as free or hidden from Rule 5 accounting.
* **D021a, D005, then D021b:** Warrant operation/result support (D021a),
  lemma-kind support (D005), and then this contract's explicit adopter migration
  (D021b) are explicit gates before C02i generated implementation evidence.
  This contract does not silently remove existing projection vocabulary or
  weaken those gates.
* **D101 applicability:** if the production ghost image uses fixed enums and
  scalar fields rather than `Bytes`, document the reviewed inapplicability of
  the byte-array-builder gate. Do not silently remove it from the queue.
* **C02a:** no `thread-any` or nondeterministic transition theorem is provided.
  Its deferral remains narrowly tied to this first deterministic T = 2 profile;
  it does not imply universal thread entitlement, progress, liveness or a spine
  theorem.
* **Composition:** scheduler-ready/Running agreement, selected-context agreement,
  blocking/wait-queue updates, yield atomicity and entry-boundary closure belong
  to a future spine contract. Pool `B = 8` mapping/reservation is another
  composition decision.
* **VOS-D068:** a shipped shape must later earn the distinct X2 host suite and
  per-trap image monitor, joined by the fail-closed identity rules in VOS01
  section 4.1. No shipped size, `-any`, SAT, X3, compiled-code, or Boot-1 result
  follows from C02c.
