# Capability Registry — Memory-only snapshot engine

This first D21h slice owns private issuer/binding/handle identities for one
selected immutable memory snapshot per root. It implements fixed read-only
budgets, independent cursors and the D21c/D21f v1 lifecycle. Origin is always
`sim`; no native/browser resource is acquired. No generated consumer guard is
activated and no package is qualified for publication.

The public root exports only `verifySnapshotReadHandle(handle, expectedBinding)`.
It returns frozen scope metadata for the exact live sealed pair, or undefined.
Metadata contains no source, mutable budget, parent authority or provider.
The expected binding is trusted program composition, not a caller-selectable
substitute for a generated library guard. Closed/terminal handles refuse.

The privileged `/host` entry exports `createMemorySnapshotIssuer(bytes, label,
readBytes, reservedBytes, readAttempts)`. Only trusted program composition calls
it and retains the frozen issuer authority. Before declared-capability use,
that program must admit original manifest/catalog/binding bytes through the
shared generator and bind the exact authorized label/limits. This constructor
validates its primitive configuration/hard ceilings but cannot authenticate
that program decision or prove source/CI/artifact policy correspondence.

A root captures0..8MiB ordinary native Uint8Array bytes, including valid empty
snapshots and excluding detached/shared/disguised views. Its `issue(readBytes,
reservedBytes, readAttempts)` creates one opaque binding and unknown handle.
Child allocation conservatively reserves the full child bytes/attempts, with
at most64 lifetime slots and no refund on EOF, error, interruption or close.
Accepted allocation remains spent if private reader construction later fails;
an allocation denied before construction changes no balances.

The handle has read/close only. Request validation precedes Busy; each accepted
read reserves its requested bytes and one attempt before provider delegation.
Partial reads do not imply EOF. Sticky EOF still spends a reservation without
another source call. Source bytes/results are copied; an invalid/no-progress/
error result terminates further reads without pretending cleanup succeeded.
Concurrent close returns Busy. Idle close logically disables reads before one
cleanup; repeated close joins the stored Promise/result, preserving cleanup Io.
There is no hidden deadline, cancellation API or default host fallback.

The private source interface is trusted composition. Public host construction
chooses only its owned memory implementation. Finite fault/deferred sources
are injected by owned package tests, never by a public provider option, global
patch or evaluated plan. Test fixtures are excluded from production packaging.
No public untrusted fault-plan schema/loader or capability-sim adoption exists.

The public TypeScript carrier remains unknown; future generated ports/guard
must narrow an actually verified handle and use their fixed trusted context.
A structural interface or cast is not a seal. Package exports expose only root
verification and privileged host construction; they alone do not prevent a
hostile same-realm program from deep-importing implementation files. Actual
independent import/effect controls and generated guard activation remain #22032.

Run `npm ci --ignore-scripts`, `npm run build`, `npm run test:coverage`. Tests
exercise original bounds, private identity, root allocation, mutation isolation,
finite faults, real deferred Busy/cleanup ordering and actual packed-artifact
same-instance/duplicate-copy controls. These finite memory tests establish no
native confinement, hostile-realm isolation or authenticated release origin.
Source/shipped runtime dependencies remain empty; compiler/type dev inputs are
pinned. Build-tool package inputs are local; this engine reads no shared catalog
file during build/test, and actual admitted program wiring remains separate.

See [D21h](../../../specs/D21h-memory-snapshot-registry.md),
[D21f](../../../specs/D21f-sealed-snapshot-binding-contract.md) and #22040/#22033.
Complete effects, source/artifact/tool/evidence/policy origin, live observation,
native/browser qualification, Warrant and F13 remain open. No registry/key/
account/enrollment operation is performed by these local build/pack tests.
