# LANG46j: early snapshots for incremental collection entries

## Problem and scope

On Linux x86-64 the shared precise-entry trampoline saves six incoming SysV
callee-saved integer words before entering compiled Rust: RBX, the caller RBP
from the frame record, and R12–R15. Incremental start and finish currently use
legacy bodies that spill registers after their Rust prologues and ignore those
early words. A live reference held in an incoming register can therefore be
missed by the incremental root snapshot or by the finish-time root rescan.

This change covers the Linux x86-64 incremental start and finish entries for
both the GC C ABI and Twig compatibility ABI. It extracts the complete
incremental entry lifecycle (start, step, finish, documentation, and existing
platform fallbacks) into a cohesive `incremental_scan.rs` module. Existing
export names and paths remain available through re-exports. No compiled adapter
frame is added. Other collection entry families and non-Linux root discovery
are unchanged.

## Required contract

On Linux x86-64, start and finish consume the trampoline's `(anchor, snapshot,
count)` arguments. They use the shared validated entry-root constructor to
retain caller-frame roots and registered globals and append the initialized
48-byte snapshot as a conservative region. Validate count, pointer, alignment,
exact snapshot placement below the anchor, frame and stack bounds, and
`MAX_STACK_SCAN` before reading snapshot words. If no phase is active, invalid
roots at start leave no incremental phase active; invalid roots at finish
abandon the current phase without sweeping. Preserve the existing active-phase
precondition and do not replace or abandon an already active cycle at start.
Keep the existing non-Linux spill-based fallback.

Start passes those root inputs to the real `FlatHeap::incremental_start`,
which shades the start-of-cycle roots. Step continues to drain the real bounded
grey worklist. Finish builds a fresh root set from its own entry snapshot and
current caller/global roots, passes it to `incremental_rescan_roots`, and only
then runs the existing `incremental_finish`. The existing Dijkstra insertion
barrier remains responsible for barriered heap stores during the mark; root
stores are covered by finish rescan. Do not change `gc-core` marking, barrier,
allocation, or sweep semantics.

The entry snapshot is conservative and may pin objects. R12 native cases are
live-register controls, not proofs that the register is the program's only
root: ambient frames can retain the same handle. SysV x86-64 has no
callee-saved floating-point registers; this contract makes no FP or
other-platform register-preservation claim.

## Regression requirements

### Native start and finish routes

Exercise direct GC and Twig incremental start routes with native callers that
hold a freshly allocated live object in incoming R12 across start. Then drive
the existing mark/finish lifecycle without another entry-root scan rescuing
the start test's object. Pair each route with a dead batch. Establish live heap
membership before reading its payload and establish that the dead control is
absent after reclamation.

Exercise direct GC and Twig finish routes with a fresh object allocated before
the cycle and omitted from the roots passed to a real `FlatHeap::incremental_start`.
After the mark is drained, place that otherwise-white object in incoming R12
across the actual native finish entry. Finish's current-root rescan must retain
it while reclaiming a paired dead batch. This object is not a newborn and must
not be retained by the born-grey allocation rule.

Seed dead candidate words only inside an owned, initialized 4096-byte caller
scratch region while allocated, then release the region normally. Do not write
to retired or unowned stack memory, zero arbitrary live storage, or claim
whole-thread sole-root isolation. Use paired liveness and reclamation checks,
not freed counts alone.

### Root and collector semantics

Use the production entry-root constructor and actual `FlatHeap` incremental
start/rescan/finish methods in an initialized synthetic fixture. Verify that
snapshot-only, caller-frame, and registered-global roots survive, an object
outside those inputs is reclaimed, and a barriered heap store during marking
keeps the installed child alive. Keep malformed-snapshot validation
fail-closed. Preserve the original Twig 13-byte reclamation assertion and the
existing entry-snapshot tests.

### Observable red proof

Commit the native regression tests while production behavior is unchanged and
obtain a behavioral red from the actual entries before implementing the fix.
The red must exercise both start and finish distinctions above. Later, a
private production-source mutant that removes only the incremental entry
snapshot region must fail the relevant liveness assertions; exact production
source restoration must recover them. A root-input observer alone is not a
liveness proof.

These finite Linux x86-64 source and native outcomes do not establish other
platform behavior, whole-package coverage, Miri status, or release
qualification.
