# VOS11 -- The Pool Contract

**Status:** Draft. The contract package `vos-pool-contract` is introduced by
VOS-C01c. The bitmap and most-general implementations are separate work
(VOS-C01i and VOS-C01a); no implementation or compiled-code proof is claimed
here. The first implementation is specified in [VOS12](VOS12-pool-bitmap-implementation.md).
X1 is pinned to `B = 8`. No second shipped width is claimed.

**Layer:** Program model, the first fixed-id pool contract. It instantiates the
contract anatomy of [VOS01](VOS01-component-contract-model.md) in the interface
and linking model of [VOS02](VOS02-interface-contracts-and-profile-linking.md).

**Parent:** [VOS00](VOS00-verified-os-program.md), sections 4, 7, 8 and 11.

**Builds on:** VOS01 (by-value operations, tiers, bounded X1), VOS02 (contract
packages, `-any`, generated checks), VOS03 (contract shape), [VOS04](VOS04-component-catalogue.md)
(pool decision and PR sequence), and the generic contract tooling in VOS04
section 5.6.

---

## 0. Scope and vocabulary

The pool manages a fixed set of opaque numeric identifiers. It answers only
which identifiers are free. It does not own or inspect the resource named by
an identifier: a frame pool does not store frame bytes, and a buffer pool does
not inspect buffer contents. Names such as frame, ASID, block and slot belong
to profile slots, not to this interface (VOS04 rule 3).

Here, `B` is the fixed shape constant that defines the identifier range
`0..B`. X1 fixes `B = 8`; the contract crate exports `B` as an associated
constant and pins `B = 8` in `contract.vos`. This is a shape constant, not a
profile-selected runtime configuration, so `init()` has no configuration
argument (VOS04 rule 8). A proof at `B = 8` says nothing about another shape.
There is no second-width claim in this contract.

An identifier is an ordinary `u8`, not an opaque generation handle. Stale
handle detection and ownership are spine concerns and are not promised here.

---

## 1. Abstract state

The abstract state is the set of free identifiers. At the X1 shape it is eight
Booleans, equivalently an eight-bit mask:

```text
M = Pool(p0, p1, p2, p3, p4, p5, p6, p7)   p_i : Bool
mem(m, i) = p_i when i is in 0..7, otherwise false
empty() = Pool(false, false, false, false, false, false, false, false)
full()  = Pool(true, true, true, true, true, true, true, true)
inv(M)  = true
init()  = full()
```

`Free` is the operation-result enum, not the abstract-state constructor.

There are 256 abstract states. `init` makes all eight ids free. A successful
allocation removes exactly one free id. Returning an allocated id makes it
free. `inv` is total, but closure is stated in the model lemmas so the contract
continues to require closure if its state is ever refined.

---

## 2. Operations and result enums

Every operation is pure, total, by-value, and bounded, with errors represented
as ordinary enum values (VOS01 section 1.1):

```rust
#![no_std]
#![forbid(unsafe_code)]

pub enum Alloc { Empty, Id(u8) }
pub enum Free { Freed, Unchanged, OutOfRange }

pub trait Pool {
    type State;
    const B: u8;
    fn init() -> Self::State;
    fn alloc(s: Self::State) -> (Alloc, Self::State);
    fn free(s: Self::State, id: u8) -> (Free, Self::State);
}
```

The enums are closed and their only payload is an identifier. `Empty` means
and only means that no valid identifier was free. `Id(id)` is always in
`0..B`.

| Operation | Meaning |
|---|---|
| `init` | Return the state in which every id in `0..B` is free. |
| `alloc` | If no id is free, return `Empty` and leave the state unchanged. Otherwise return exactly one free id and remove only that id. |
| `free(id)` | If `id < B` and it was allocated, return `Freed` and set only that id free. If already free, return `Unchanged` and leave the state unchanged. If `id >= B`, return `OutOfRange` and leave the state unchanged. |

`free` has no hidden partial-success case: the old state is returned for both
`Unchanged` and `OutOfRange`. The invalid value `255` is an explicit boundary
case, in addition to the full-byte model domain.

---

## 3. Tiers

### 3.1 Safety

For every state, `alloc` obeys the relation:

* `Empty` iff no id in `0..B` is free, with the state unchanged; or
* `Id(id)` for one id that was free, with the result state equal to the old
  state except that `id` is now allocated.

The contract permits any safe choice among the free ids. `free` is exactly the
transition in section 2, including the invalid-id no-op. These rules establish
that the pool never allocates an occupied id, never allocates two ids in one
call, and never changes an unrelated membership bit.

### 3.2 Policy

The policy tier selects the lowest-numbered free id. When no id is free it
returns `Empty`. This fixes the deterministic behavior needed by profiles that
require a canonical choice for noninterference or replay.

### 3.3 Canonical

The abstract state has one canonical bitmap representation. `init` represents
`full()`, and every operation starting from the representation of an abstract
state returns the representation of its specified abstract successor. The
pool bitmap is scheduled as a canonical implementation. A freelist or another
history-bearing representation is not authorized by this tier.

### 3.4 Any

The most-general implementation may choose any free id on `alloc`, while
preserving every safety guarantee. `alloc` may not return `Empty` when any id
is free. The `-any` contract is tested over a full-byte oracle choice, including
all `u8` values. For each choice value that is a free id, allocation returns
that id; an unavailable or out-of-range choice falls back to the lowest free
id; an empty set returns `Empty`.

The oracle is evidence state only. It is private to the implementation,
unchanged by both operations, and dropped by abstraction. The contract fixes
the oracle width and preservation behavior so the later `-any` cannot silently
sample or narrow the oracle domain.

---

## 4. Model lemmas and bounded evaluation

The contract package owns compact model-level lemmas in `warrant/lemmas.part`;
each lemma has its own admitted mutant, and `vos-link check-contract` evaluates
the lemma and mutant over the full binder domain. Independent controls establish
that the policy relation implies safety for `Empty` and every `Id` byte (using
an explicit Boolean tag, not a sentinel), that `lowest` is below every free id
(rather than comparing it only with itself), that `put` changes only the
indexed bit (rather than relying on the same helper used by the abstract
transitions), and that `Id(255)` is rejected explicitly.
The shared `contract.part` uses the fixed shape literal and stays self-contained:
`gen-doc` copies it into implementation documents, where the evaluator-only
`cfg_B()` model is not injected. The configuration lemma belongs in
`lemmas.part`, which `check-contract` evaluates with its generated `cfg_B()`
model; it ties `contract.vos`'s `B = 8` to the Warrant range predicate and is
tested by the tool-generated `B = 7` and `B = 9` configuration mutants.

The X1 domain includes all 256 abstract states and every `u8` free argument,
including `255`. The any-tier free operation's oracle-preservation obligations
are partitioned into 64 claims. Claim `k` binds all 256 masks, all 256 free-id
values, and one of four oracle values `4k..4k+3`, expanded from two Boolean
binders. Each claim therefore has 262,144 cases; the 64 claims collectively
cover 16,777,216 distinct `(mask, id, choice)` triples. The binder domain is
unrefined, and no claim exceeds the 400,000-case per-claim budget. Each claim
states that the free operation preserves the raw oracle, agrees with the
abstract free result, and returns the abstract successor. The operation image
is first in the conjuncts so a later operation fault has a claim-specific
control.

These 64 claims are **implementation obligations**, not contract model lemmas.
C01c separately parsed and type-checked all four obligation parts in
declaration-only canonical or any contexts. `vos-link check-contract` admits
the parts but evaluates only the contract model lemmas and their mutants; it
does not type-check or evaluate implementation obligations and does not report
their case counts. The any-tier part also binds abstraction over every built
pool state and every oracle value (`alpha_build_with_oracle`, 65,536 binder
assignments). The 16,777,216 total is binder-product arithmetic, not a
measured run. C01a must run the generated evidence, verify each measured claim
stays within budget, and report the counts. The compact contract lemmas and
their mutants are evaluated by C01c; their measured counts alone appear in
`warrant/lemmas.table`.

---

## 5. Contract package and evidence boundary

VOS-C01c adds only `vos-pool-contract`: the Rust trait and closed enums,
`contract.vos`, `warrant/contract.part`, the model lemmas, tier obligations,
per-lemma mutants, generated `warrant/lemmas.table`, package metadata,
`BUILD`/`BUILD_windows`, README and changelog. `vos-link gen-contract`,
`check-contract`, `gen-build`, and `check-component` are the generic tooling
specified in VOS04 section 5.6. The contract crate has no runtime implementation.

Contract evaluation is model evidence for these lemmas, not proof of Rust
implementation behavior or compiled code. Model-SAT is opt-in for contract
crates and is not enabled here. X3 compiled-code evidence, implementation
benchmarks, and any proof at a second width belong to later work.

---

## 6. Explicitly unscheduled work

`pool-freelist` and every other freelist representation are **unscheduled**.
This contract does not promise a representation tier or authorize a freelist
implementation. Its implementation, resource bounds, and evidence require a
separate scheduled change.

The interface does not create generation handles, ownership checks, resource
zeroing, resource contents, or OS-specific frame/ASID/buffer policy. A spine
may issue a zeroing command separately through its effect channel.
