# LANG46e: Linux x86-64 ordinary full safepoint register roots

Both `__gc_safepoint` and `__twig_gc_safepoint` must consume the six-word
pre-prologue snapshot from LANG46d when pacing selects the ordinary full,
nonmoving precise collection. Their current dispatcher ignores that snapshot
and rescans compiled collector scratch through `collect_precise_from`.

The two Linux x86-64 naked entries pass `(anchor, snapshot, count)` to a
matching dispatcher. Preserve pacing, automatic-minor attestation and the order
of minor/compacting policy decisions. Only the ordinary full branch uses the
existing validated entry-snapshot collection body. Other policies and platforms
retain their current root discovery. Missing or invalid snapshot bounds refuse
the ordinary full cycle without freeing objects. Do not omit live caller frames,
globals or incoming nonvolatile registers to improve a reclamation count.

## Paired regression obligations

Exercise both actual exported safepoints from naked SysV callers. Allocate a
fresh handle directly into R12, without storing it in the caller frame, and
force the ordinary full policy with raw heap setup that does not trigger an
allocation-time collection. Check the handle survives, a collection occurs and
a root-free batch is reclaimed. Ambient conservative Rust frames may retain
some stale values; this is not a sole-root proof.

A test-only, thread-local observer may record root-input intervals at the shared
entry constructor. Check the actual safepoint uses the validated snapshot and
that its roots exclude the compiled cold prefix, except for the initialized
48-byte snapshot. This observer changes collector stack layout; do not use it
to infer historical stale-word locations or producers. The existing isolated
synthetic root-set test separately checks snapshot/caller/global liveness and
cold-prefix reclamation without ambient-stack ambiguity.

The current dispatcher must fail the new actual-entry route regression before
production changes. A production dispatch counterexample must fail it again,
then exact source and complete native-image restoration must restore passes.
Run affected package tests and strict Clippy, retain whole images and inspect
the two entry sequences and unwind records. Keep the original Twig 13-byte
assertion unchanged. This bounded repair does not satisfy full frontend/native
integration, other collection families/platforms, source admission, complete
coverage, applicable Miri, CI or release qualification.
