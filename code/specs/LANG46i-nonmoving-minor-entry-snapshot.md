# LANG46i: early snapshots for non-moving minor entries

## Problem and scope

On Linux x86-64, the precise-entry trampoline saves six incoming SysV
callee-saved integer words before entering compiled Rust. The direct
non-moving-minor entry and the non-moving-minor branch of both safepoints
currently reach `collect_minor_precise_from(fp)`, which spills only after its
Rust prologue. That body does not consume the trampoline snapshot. A young
object held in an incoming callee-saved register can therefore lack an
explicit root at this entry, even though the collector's stack walk and
remembered set are otherwise correct.

This change covers Linux x86-64 direct `__gc_collect_minor_precise` and
`__twig_gc_collect_minor_precise`, plus the policy-selected non-moving minor
branch of `__gc_safepoint` and `__twig_gc_safepoint`. It does not change moving
minor, full collection, unrelated entries, or non-Linux root discovery.

## Required contract

All four Linux x86-64 routes must use the trampoline's six initialized words:
RBX, the incoming caller RBP loaded from the anchor frame record, and R12–R15.
Reuse the validated entry-root construction from LANG46g/LANG46h: retain
precise caller-frame slots and registered global slots, then add the early
snapshot as an initialized conservative region. Check the count, pointer,
exact 48-byte placement below the anchor, alignment, frame and stack bounds,
and `MAX_STACK_SCAN` before reading snapshot words. A failed validation must
refuse the cycle without freeing objects.

The direct body must check the `auto_minor` barrier attestation before reading
stack roots or the snapshot. Preserve safepoint dispatch order: overall
collection eligibility, attested minor scope, then `should_compact_minor`;
when that last predicate is false, perform the non-moving minor collection
through the snapshot-aware body. Preserve globals, caller roots, remembered
set behavior, and existing non-Linux bodies. Do not weaken barrier obligations
or change `collect_minor_mixed` semantics.

The six-word snapshot and conservative caller regions can retain and pin
objects. Native live-register tests must describe R12 as a live control, not a
sole-root proof: ambient frames may also retain the handle. Linux SysV x86-64
has no callee-saved floating-point registers; this contract makes no FP
preservation claim and no claim about other platforms.

## Regression requirements

### Four real native routes

Exercise direct GC, direct Twig, GC safepoint, and Twig safepoint routes with
native x86-64 callers. Train the real heap policy using six actual
full cycles with low moving-average survival and low final fragmentation. The training
must produce `should_collect_minor() == true` and
`should_compact_minor() == false`; assert both predicates immediately before
the safepoint calls. Do not mutate policy/profile fields or bypass the actual
policy thresholds. Fragmentation is based on object counts, not payload bytes.
Run five cycles with ten leaf objects and no survivors, then one cycle with ten
leaf objects and seven survivors. The survival EMA becomes 0.14 and the final
fragmentation estimate is 0.3, satisfying the two independent policy signals.
Allocate the young live/dead pair only after training and provision enough
heap budget to avoid an unintended allocation-time collection.

For each route, keep a live young handle in incoming R12 across the entry,
alongside a distinct dead-young control. Initialize any seeded scratch words
only within a currently allocated, caller-owned fixture region. Assert the
real collection-count change, returned handle and live heap membership before
reading its marker, and absence of the dead control from the heap afterward.
The non-moving route must leave the live handle at its original address. These
paired assertions establish survival and reclamation without claiming that
R12 is the only live root or relying on `freed` count alone. Do not zero or
write arbitrary stack storage.

### Root construction and collector semantics

Exercise the production root constructor and actual
`FlatHeap::collect_minor_mixed` with an owned, initialized fixture region.
Keep the snapshot-only and caller-region objects alive in place, keep a
registered-global object alive in place, and reclaim an initialized cold
object that is outside every root input. This synthetic case establishes
snapshot, caller, global, and cold-object semantics independently of ambient
Rust frames. Existing snapshot validation and caller/global assertions remain
intact.

### Attestation negative control

Before attestation, direct GC and Twig non-moving-minor entries must return
without running a collection. Their production path must reject the call
before stack or snapshot root discovery. Keep the existing compacting-entry
attestation controls unchanged.

### Observable red proof

The native live-register fixture must fail against the pre-fix production
route for a behavioral reason and pass with the fix. A root-input observer
alone is not proof of liveness. Use a meaningful production mutant that
removes the new body's incoming-snapshot region, show the regression fails, restore
the exact production source, and show it passes again. Preserve and verify
the complete test executable/image for each phase; do not infer results from
partial output. Keep the existing original 13 snapshot assertions unchanged.

These finite Linux x86-64 outcomes do not establish other-platform behavior,
general collector correctness, complete coverage, Miri status, or release
qualification.
