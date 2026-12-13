# VER35bv — Fixed MIR structured root refusal data

#21304 precedes further instrumented MIR coverage. First implement a host-free
fixed typed-MIR error predicate, reusing the strict pinned diagnostic decoder.
No native source/mode/runtime changes in this first bounded prerequisite.
Existing raw-text controls and all earlier data profiles remain unchanged and
cannot inherit a stronger structured claim.

`ver35_mir_refusal.require_mir_type_error(payload)` accepts only the existing
decoder's bounded pinned JSON diagnostic byte format. Trusted fixed fixture
bytes are exactly the original compiler type-error fixture, with one wrong-
typed string literal in `pub fn mismatch() -> u32`. The expected file role is
/input/mir-fixture.rs; neither a path, source, code, span, policy or mode override
is accepted. Do not import the host compiler module to acquire this constant.
The later owning assembler will stage the same retained fixed bytes.

Require exactly one top-level E0308 error root. Every other top-level error
must be a permitted pinned abort summary, with at most one such summary.
Require exactly one primary span on that E0308 root, direct/unexpanded, naming
the fixed fixture role and lying nonempty wholly inside its independently
computed string-literal byte region (including quotes). Other secondary spans
remain validated data; children/rendered/source/error-message text cannot
provide the required root code or primary witness. Reject unrelated root
errors, malformed/ambiguous roots, child-only or misleading rendered codes,
expanded/wrong-file/wrong-region/empty/multiple primary spans and all decoder
budgets/schema/type refusals. This finite predicate does not authenticate a
compiler, source execution, semantic correctness, capability honesty or release.

Return frozen fixed case/code/span and source/stderr identities with explicit
data-only, unauthenticated/unbound and capability/eligibility-not-evaluated
states. No payload/path/message text enters refusals or metadata. Fabricated
internally valid diagnostics may satisfy this data predicate; later assembly
must independently own source/ELF/tool/runtime/exit/output context and cleanup.

Use inert JSON controls for root/child/rendered/primary/expansion/file/region/
type/schema/budget ambiguity and misleading source strings, immutable result,
fixed refusal privacy and pure import/computation with denied host backends.
Meaningful coverage, full VER35/registry/Ruff/docs/lessons/changelog checks and
independent exact-head read-only review before push. Subsequent committed spec
must add a closed JSON MIR native mode/profile and actual owned isolated run;
this slice executes/parses no native program/profile, accepts no host backend
or generic expected-source policy, adds no CLI or executor/store. F13 remains
unavailable; no package publication, key/account operation or qualification.
