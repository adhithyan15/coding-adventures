# VOS12 -- The Pool Bitmap Implementation

**Status:** Draft for VOS-C01i. This document specifies the first implementation
of [VOS11](VOS11-pool-contract.md), `vos-pool-bitmap`. It is evidence at X1,
`B = 8`, only. It makes no second-width, SAT, X3, or compiled-image claim.

**Layer:** Program model implementation. The package implements the
`vos-pool-contract` interface and its safety, policy and canonical tiers.

**Builds on:** VOS01 (component shape and X1 evidence), VOS02 (generated
implementation documents and ghost face), VOS03 (SH1-SH19), VOS04 (component
evidence and package rules), and VOS11 (pool contract and resource ceilings).

---

## 0. Scope

The package is the canonical one-byte bitmap implementation of the pool
contract. Its state records only which ids in `0..8` are free. It does not store
or access the frame, ASID, buffer, or other resource named by an id. The
freelist representation is unscheduled.

The package is kind `production`, class K, implements `vos-pool-contract`, and
carries exactly `safety`, `policy`, and `canonical`. Its evidence-only Cargo
feature is `ghost`. The shipped face is `no_std`, has no unsafe code, no heap,
no static state, and no panic path. It denies
`clippy::arithmetic_side_effects`.

## 1. Representation and transitions

The production state is a private `u8` mask. Bit `i` is one exactly when id
`i` is free. The only state is that byte; there is no cached count, cursor,
history, or oracle. The representation is unique for every abstract free set.

* `init()` returns `0xff`, the mask with all eight ids free.
* `alloc(s)` checks ids in ascending order. At the first set bit it returns
  `Alloc::Id(i)` and clears only that bit. If all bits are clear it returns
  `Alloc::Empty` and the original state.
* `free(s, id)` returns `Free::OutOfRange` and the original state for `id >= 8`.
  For a valid id whose bit is set, it returns `Free::Unchanged` and the original
  state. For a valid id whose bit is clear, it returns `Free::Freed` and sets
  only that bit.

Use fixed byte masks and explicit branches for the eight ids, or an equally
bounded form whose shift operands and costs satisfy VOS01 SH6-SH9. No runtime
library bit scan or division is part of the cost argument. The production
operations remain total for every `u8` input.

## 2. Resource claims

The implementation's `bound` rows must not exceed the VOS11 contract ceilings:

| Operation | Maximum depth | Maximum heap | Maximum steps |
|---|---:|---:|---:|
| `init` | 2 | 0 | 80 |
| `alloc` | 2 | 0 | 160 |
| `free` | 2 | 0 | 160 |

These are the contract limits, not measured costs. The generated evidence
manifest records observed bounds for its bound calls; this X1 evidence is not an
RV32 instruction proof or a compiled-code proof.

## 3. Abstraction and evidence face

The `ghost` feature contains an `Image` with exactly the production state's
field and type, an `AbsW` record representing the eight free-set Booleans, and a
`CfgB` record. `alpha_w` reads the ghost image mask into the interim `AbsW`
word; the Warrant model function `dec` maps that word's bits to the eight
abstract free-id Booleans. `build` is the inverse bitmap construction. `init`
and the allocation and free output/image projections are bound to wrappers
that forward once to the production trait by UFCS. `alpha_w` is the
evidence-owned image projection and does not invent an interface method. The
configuration wrapper returns
`<BitmapPool as Pool>::B`, pinned at 8 in `contract.vos` and by an implementation
example.

Every ghost item and crate-root ghost re-export follows SH17's `vos_ghost_`
prefix. Each state forwarding wrapper exhaustively destructures the concrete
state, makes one UFCS call and reconstructs the image. `ghost` is disabled for
the shipped face and enabled only for evidence. SH17 validates the reserved
`vos_ghost_cfg_` configuration getter shape and its crate-root export (VOS-D156,
merged in PR #20415). This crate's getter returns the pinned `CfgB` record through
the associated constant and is covered by the final shape gate; no implementation
exception is needed.

The Warrant implementation block has the shared fixed vocabulary required by
VOS02: `Impl`, `AbsW`, `CfgB`, `init`, `alloc_out`, `alloc_img`, `free_out`,
`free_img`, `alpha_w`, `cfg_b`, `build`, and `inv_impl`. The generated document
copies VOS11's contract and tier obligations; it is produced by `vos-link
gen-doc`, never hand-edited. The document's examples pin `B = 8` and a
non-empty allocation result so the `field-zero` control is observable.

## 4. Independent tests and generated evidence

The handwritten `tests/behaviour.rs` uses a plain `[bool; 8]` reference model,
written independently of the bitmap helpers. Since the production field is
private, a reference-state observer clones the state and drains the clone using
the public `alloc` operation, checking the ascending ids against the model.
Any public-operation setup step is checked against the reference immediately;
the setup must not silently build a different state. Tests cover initialization,
all 256 reachable masks, allocation through empty, all 256 free-byte arguments
for every mask, duplicate frees, invalid ids including 8 and 255, exact
single-bit transitions, and allocate/free round trips. Plain behavior tests do
not construct arbitrary concrete masks or claim to do so; the ghost Warrant
image builds any of the 256 masks directly for generated evidence.

The generated suite contains every VOS11 implementation obligation and no
substituted result. There are ten claim names across the three carried tiers.
The domain arithmetic is 197,892 exhaustive cases in total; the largest
individual binders are 65,536 cases for free over every mask and byte id. These
are arithmetic expectations, not run results. No individual claim exceeds the
400,000-case exhaustive budget. The generated property suite runs at least
4,096 cases per claim, the fuzz suite at least 5,000 iterations per claim, and
the manifest records actual counts and verdicts. The source manifest frames
only `src/`, as required by the harness.

`warrant/sabotage.plan` names controls for every bound fault and every claim
calling a bound operation. Each planned control runs with
`scripts/warrant_negctl.py` and must report a failing claim in the expected TAP
shape. Controls must be effective: in particular, the initialization and alpha
record faults must be attacked separately, and the allocation and free output
and image claims must detect their respective result and state faults. The
handwritten reference tests, generated exhaustive/property/fuzz suites, and
sabotage runs are distinct evidence classes.

The generic component kit is the acceptance gate: `gen-doc` and `check-doc`,
`gen-build` and `check-component`, the shape and capability checks, generated
harness drift checking, coverage, and the generated evidence manifest. The
package includes both generated `BUILD` and `BUILD_windows`, a 95% line coverage
floor for `src/`, README, changelog, Rust package metadata, an empty
`required_capabilities.json`, and a build-tool selection row. C01i must run the
full `warrant-grammar` and `ca-assurance-report` test suites because the new
document and bindings are repository-wide inputs.

## 5. Evidence boundary

The generated exhaustive, property, fuzz and sabotage evidence tests source
behavior at B = 8 under the ghost adapter. They do not prove the compiled
binary, RV32 instruction costs, another B, or SAT. `vos-pool-contract`'s
`check-contract` table is evidence for contract model lemmas, not for this Rust
implementation. Implementation SAT remains unavailable until VOS-029 and X3
is separate work; this package reports no SAT or X3 evidence.
