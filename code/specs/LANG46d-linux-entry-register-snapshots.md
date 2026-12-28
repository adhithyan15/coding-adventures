# LANG46d: Linux x86-64 entry-owned GC register snapshots

## Problem and bounded scope

LANG46c located literal-buffer candidates in not-yet-written collector-frame
scratch. Removing that span without first preserving incoming live registers
could miss values a compiled prologue saves there. This change first addresses
Linux x86-64 full nonmoving precise collection through both
`__gc_collect_precise` and `__twig_gc_collect_precise`. It preserves the existing
13-byte regression assertion. It does not qualify other platforms or entry
families.

## Entry contract

The Linux x86-64 naked anchor trampoline builds its existing saved-RBP/return-PC
record, then reserves an initialized 48-byte snapshot before calling any compiled
body. The six words are incoming RBX, incoming RBP, R12, R13, R14 and R15, in that
order. Incoming RBP comes from the saved word at the anchor, not the trampoline's
new RBP. System V x86-64 has no callee-saved SIMD registers; this scope makes no
claim about Win64 XMM or AArch64 integer/FP capture.

The trampoline passes `(anchor, snapshot_address, 6)` in RDI, RSI and RDX. It
keeps System V call alignment, restores its allocation and incoming RBP, and
preserves every nonvolatile register. DWARF CFI continues to describe the saved
frame record and CFA throughout the allocation and return. Other Linux precise
entry bodies may ignore the extra argument registers and retain their existing
conservative scan; their changed stack layout is not an unchanged-image claim.
Non-Linux trampoline implementations remain unchanged.

## Full collection roots

The two named full-collection entries use the trusted entry snapshot explicitly.
The walker starts at the anchor with the mutator lower bound equal to the
anchor, and the six initialized snapshot words are a separate conservative
region. Registered globals and the existing mapped/unmapped caller-frame
classification remain roots. Compiled collector-body scratch is excluded only
because the incoming nonvolatile register values were captured before any
compiled prologue. Internal safepoint dispatch and other collection families
retain their prior conservative bodies in this initial slice. LANG46e extends
only the Linux x86-64 ordinary full safepoint branch to this snapshot contract;
minor and compacting branches retain their existing discovery.

Missing/invalid stack bounds or an invalid snapshot contract must refuse the
cycle without freeing anything. This is not permission to skip a live mutator
frame or silently discard an unsupported register class.

## Regression and validation obligations

Before the fix, a real native regression exercises the production trampoline
with a three-argument probe. A naked caller sets known nonvolatile values and
clears RSI/RDX. The probe checks the count and expected snapshot address before
any dereference; the old trampoline's missing snapshot therefore causes an
ordinary assertion failure, not an invalid-memory read. The same tests must
pass after the fix and check both all six captured values and preservation of
the caller's registers. A production capture omission must make them fail.

Add root-input controls for the real full-entry constructor, including the
initialized snapshot and no collector scratch span, while preserving caller
frames and globals. Run affected package tests, strict Clippy, actual linked
image/disassembly/unwind checks, and exact source/native-image restoration after
a production mutant. A separately specified consumer check may relink an
already retained whole fixture object against the newly built runtime; that
does not reuse its old Cargo target or transfer frontend/build qualification.

All source admission, independent line and branch coverage, property/Warrant,
hostile/fuzz, applicable Miri, other-platform, review, CI and release obligations
remain separate and unfinished until actually satisfied. This is a bounded
repair candidate, not a package qualification or a waiver of those gates.

## Packed stack-map arrays at the C ABI

The stack-map registration pointers name readable byte ranges, but are not
required to have the natural alignment of their element types. A backend may
place `u32` PC offsets and slot counts directly after variable-length code in a
packed pool; those labels can be at byte offsets 1, 2, or 3 modulo four. The
registry must therefore read each `u32`, `u16`, and `i32` element with an
unaligned load into owned values before building `StackMapRecord`s. It must not
construct aligned Rust slices over those input ranges.

This changes no stack-map meaning or rejection policy: every supplied PC,
frame-size, mask, count, and slot is preserved; optional frame-size and mask
arrays remain null-as-zero; a null flat-slot pointer is still valid only when
all effective counts are zero; negative counts remain clamped to zero. The
caller must still provide readable extents for all counted elements and keep
pointer arithmetic within `isize::MAX`. The same byte-alignment contract applies
to direct per-function registration and entries passed through the module table.

The regression constructs packed arrays at byte offsets 1, 2, and 3 and verifies
that all fields and flattened slots resolve unchanged. A second control covers
misaligned required arrays with null optional arrays and null flat slots for
zero or negative counts. Existing aligned-array, rejection, overlap, and
flattened-slot assertions remain in force.

## Validation observations

At source revision `28cfe5268d77281c69ff9049c64867351fea4a96`, Linux x86-64
with pinned Rust 1.100.0 and the unoptimized, frame-pointer profile completed all
58 collector-package tests. A private production counterexample omitted the R12
capture and incorrectly refused packed counts; the four intended regressions
failed while 54 controls passed. Restoring the source restored all 58 passes and
the exact complete native images. Clippy passed with warnings denied.

The retained fixed object whose inline PC/count tables are both 3 modulo 4
previously aborted at aligned Rust slice construction. Relinking the unchanged
control object against the rebuilt runtime returned 42. The unchanged
helper-frame reclamation fixture returned 13 with the same runtime. Both native
programs had empty output and their complete executable images were retained.
These are component composition checks with existing objects, not a new frontend
compilation or a rerun of the original Twig test; its 13-byte assertion is
unchanged. The issue remains #23858 until its remaining acceptance is verified.

Both full-entry machine sequences and matching unwind records were inspected
in the retained test image. The incoming six-word snapshot and caller/global
roots are covered by separate transport, isolated root-input, and direct entry
controls. This finite evidence does not establish complete line/branch coverage,
all source-instance closure, other collection families/platforms, Miri or package
qualification. Later documentation-only heads do not inherit exact-head gates.
