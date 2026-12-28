# LANG46h: early snapshots for moving minor entries

## Problem and scope

The Linux x86-64 entry trampoline captures the incoming SysV callee-saved
integer words before entering compiled Rust. The direct minor compacting
entries and the moving-minor branch of the GC and Twig safepoints currently
route to a compiled body that performs a later register spill. A young object
kept only in an incoming callee-saved register therefore has no explicit
pre-prologue root input to the moving minor collector. The minor collector may
relocate survivors, so a missed live handle can become stale after the cycle.

This change is limited to the Linux x86-64 moving minor collection path through
the direct `__gc_collect_minor_compacting` and
`__twig_gc_collect_minor_compacting` exports, and through the
`should_compact_minor` branch of `__gc_safepoint` and
`__twig_gc_safepoint`. Minor precise collection without compaction, incremental
collection phases, other collection entries, and non-Linux implementations
remain outside this change.

## Required contract

The selected Linux x86-64 entries must pass the trampoline's six initialized
words: RBX, the incoming caller RBP loaded from the anchor frame record, and
R12–R15. Root construction must reuse the validated entry-root contract from
LANG46g: include caller-frame roots and registered global slots, then add the
early snapshot as an initialized conservative root region. Validate the count,
pointer, exact 48-byte placement below the anchor, alignment, frame bounds,
stack bounds, and `MAX_STACK_SCAN` before dereferencing the snapshot.

Preserve the `auto_minor` attestation gate at direct minor-compacting entries.
Preserve safepoint policy precedence: overall collection eligibility first,
then attested minor scope, then `should_compact_minor` versus non-moving minor
collection. Do not weaken write-barrier obligations or alter the moving minor
collector's existing survival, pinning, relocation, or rewrite behavior. Keep
the non-Linux body and routing unchanged. Linux x86-64 has no SysV
callee-saved floating-point registers; this contract makes no FP-register or
other-platform claim.

The snapshot is a conservative region. An object named only by a snapshot word
or by a caller conservative region is therefore pinned by the moving collector;
this change does not make those handles relocatable. A precise registered
global slot remains eligible for relocation and must be rewritten by the
collector. Caller/global coverage remains required even when a snapshot root
also names a live object.

## Regression requirements

### Four native entry routes

Exercise the same real moving-minor policy through all four routes:

1. direct `__gc_collect_minor_compacting`;
2. direct `__twig_gc_collect_minor_compacting`;
3. GC safepoint moving-minor branch;
4. Twig safepoint moving-minor branch.

Use real heap allocations and policy training, not a private profile or policy
override. Train the real policy with five cycles whose survival ratio is at
most 0.1, retaining at most one object per cycle while creating enough dead
objects to cross the actual minor-collection threshold. Then allocate two
young 1 MiB objects, one live and one dead, and establish that the next entry
selects collection, minor scope, and minor compaction before calling it. The
live handle must be carried solely in an incoming callee-saved register across
the entry. After collection, establish live heap membership before reading
payload bytes, prove the dead handle is no longer a heap member, and check that
the snapshot-only live object survives pinned plus the collection-count change.
Keep diagnostic addresses outside registered roots and do not use a freed
handle as a live fixture input.

### Root-construction and real-collector coverage

Use the production root constructor and actual minor compacting collector with
a safely owned, initialized fixture stack region. Independently establish that
the snapshot-only and caller-only objects survive pinned, a registered-global
object moves and its global slot is rewritten, and an initialized cold object
outside all root inputs is reclaimed. The fixture must own every word it seeds;
write stale candidate words only while the fixture region is allocated and
live, and do not write to retired or unowned stack storage. Keep the original
LANG46g caller/global-root assertions intact. Reject malformed snapshot count,
pointer, placement, alignment, and bounds before reading any snapshot word.

### Attestation negative control

With minor collection unattested, direct GC and Twig minor-compacting entries
must remain safe no-ops and must not run a minor collection. Preserve this
existing gate while adding early snapshot routing.

### Observable red proof

The native live-register fixture must fail against the pre-fix production route
for a behavioral reason before the implementation is changed, and pass after
the fix. A test-only root-builder observation is not sufficient as the sole
proof. The owner must record the exact source/profile and actual test outcomes
for red, fixed, and restored-production-mutant phases. Retain the whole test
executable through child completion before interpreting outcome logs, then
verify the whole bytes. These finite Linux x86-64 results do not establish
other-platform behavior, general GC correctness, coverage, Miri status, or
release qualification.

## ABI and unwind requirements

Keep the existing Linux x86-64 naked trampoline frame record and DWARF CFI.
The RBP-based CFA remains stable while the 48-byte snapshot area is reserved
below the anchor; the saved caller RBP continues to come from the anchor's
frame record. Pass the anchor, snapshot pointer, and count through the same
SysV argument shape already used by full precise and compacting entries. Do
not claim callee-saved FP capture on this ABI.
