# VER35cs — Size concrete statement production before source-bundle admission

#21346 follows pure VER35cr/#21345 under #21184/#21161/#21158. This first
phase specifies and sizes a readable concrete emitter; no production native
integration or successful compiler run is implied by formatting a prototype.
Current producer62633bytes leaves2903bytes under unchanged65536legacy cap.

The eventual fixed producer emits exactly VER35cr's canonical bounded packet.
Freeze and sort local MIR keys, refuse more4096, query optimized_mir only for
Fn/AssocFn keys, and retain every selected body in owner order. Body must be
untainted/nonempty, at most4096local declarations; global declarations65536,
blocks2048 and statements65536, all checked before collection. Record exact
local_decls length including return place, each BasicBlock index and each
statement index. No Debug output, source symbols or candidate paths in tags.

Exhaustively match the pinned twelve StatementKind variants. Assign delegates
to an exhaustive thirteen-variant Rvalue tag match; Intrinsic delegates to the
two NonDivergingIntrinsic variants. Only StorageLive/Dead project Local indices
and independently check them against the owning body. All other optional data
is null. Missing future compiler variants must be a compile error or explicit
refusal, never a wildcard default tag. No type/place/operand/effect inference.

All statement queries precede a final unchanged callee_import_context query
on the same TyCtxt. Embed its object without reassigning indices. Independent
VER35cr decoding must require exact bodies/blocks/counts and nested inventory/
crate identities; any late-query mismatch refuses, never repairs or joins a
separate invocation. Apply512KiB aggregate wire bound during collection and
after final composition; use existing fixed refusal boundary if exceeded.

Measure the complete formatted helper functions, not a code-golf estimate.
Keep the draft in private research storage, run the pinned rustfmt and retain
byte counts against the unchanged original source. Count integration hooks
separately; helpers alone exceeding2903 already establish a lower-bound need.
Do not call a syntax-formatting pass a typechecked producer or actual observed
statement coverage. Before shipping anything, actual isolated build and strict
independent admission/controls remain mandatory.

If the concrete readable implementation exceeds65536, record private sizing
evidence and public counts in #21346/#21331/#21158, leave native work blocked,
and reprioritize the separately versioned sealed source-bundle prerequisite.
Never widen the old cap, rewrite legacy profiles, strip explanatory comments
or inherit old source/ELF/coverage evidence. Source-bundle bytes/manifest/hash,
closed roles and production/instrumented build context must be explicit before
later compilation; pure admission and actual build may be separate slices.

Later native integration needs separate closed fixture/installed aliases and
standard cases excluded from old capture selectors, original trusted inputs,
candidate-free harmless positive and unsupported/type/budget controls, actual
sensitive-category witnesses where supported, source-before-tools admission,
independent pure packet checks and strict teardown. Earlier fixed outputs/
argv/owners remain unchanged. Installed capture and fresh native coverage are
separate work; unobserved category/query/operand/type/SDK/implicit/source/effect/
origin/eligibility obligations remain. No package executes or release qualifies;
F13 unavailable; no registry/key/account action.

The retained pinned-rustfmt design prototype measures6542bytes for helpers
alone. Added to unchanged62633-byte source, the lower bound is69175bytes,
3639bytes over the legacy cap before integration hooks. Formatting succeeded;
typechecking, production integration and native coverage were not performed.
The native implementation is blocked on #21331's separately versioned sealed
source admission. Preserve the legacy source/profile/cap rather than folding
this prototype into it.
