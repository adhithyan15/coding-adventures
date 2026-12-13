# Nib four-bit compiled conformance

Under #21126, use small languages to isolate shared runtime semantics before
replaying equivalent paths in Twig. Nib's `u4` wrapping addition currently
stays on the interpreter tier: JIT specialization excludes `u4`, while its
compiled result masker handles only widths 8, 16 and 32. Nib saturating
addition lowers through wide arithmetic and already compiles. Oct `u8`
addition already compiles and wraps modulo 256.

## Bounded change

Admit `u4` as a concrete JIT specialization type and apply the existing result
masking mechanism with four bits. Preserve all existing refusal, argument-kind,
trap and effect checks. Do not widen the JIT's function-signature admission;
Nib's actual integer ABI uses `i64` parameters/results. This change does not
add intel4004 support (#21114) or qualify all backends or Twig refinements.

## Executable evidence

From actual Nib source, explicitly compile a two-argument `u4` wrapping-add
function and a saturating-add function. Require a compiled cache entry and
invoke the cached backend directly, then check the compiled execution counter.
Enumerate all 256 pairs in [0,15]². Compare wrapping with `(a+b)%16` and
saturation with `min(a+b,15)`, independently of emitted instruction structure.
Run the uncompiled IIR interpreter separately against the same oracle.

Retain Oct as a different-width control: compile actual `u8` addition and
enumerate all 65,536 pairs in [0,255]² against modulo 256, again requiring the
compiled path and exact execution count. These are complete finite input
domains for the named functions, not full language or backend coverage.

Before the fix, require the Nib wrapping test to fail at compilation refusal.
Afterward, mutate the production four-bit result mask to eight bits, build and
execute the unchanged Nib test, and require wrong-value failures rather than
compile failures. Restore production source and rerun unchanged tests. Retain
the executed binaries, source/tool identities and process results. Add direct
four-bit arithmetic tests where they protect the shared masking boundary.

Run affected full package tests and Clippy; independently review the frozen
change before pushing. Warehouse locally while the current delivery PR waits
on CI; preserve normal review, coverage and release gates.
