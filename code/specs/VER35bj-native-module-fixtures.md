# VER35bj — Pinned native resolver module fixtures

#21289 continues the reviewed VER35bi pure receiver. Add only module-fixture
to the pinned definition driver: fixed ver35_definition_fixture,
/input/module-fixture.rs, /out/module-projection.json, the existing compiler
arguments plus --error-format=json. No installed mode or caller flags/paths.
Preserve every previous mode, packet, command and refusal status.

At after_analysis enumerate every local module definition, <=256 modules and
the prior4096definition cap. Read direct resolutions().module_children and
ambig_module_children entries; retain each table's presence rather than using
module_children_local's missing-to-empty default. Produce each normal child
and both ambiguity roles from actual ModChild fields. Checked ASCII ident
<=128, Res::ns to type/value/macro/unknown, Res::Def actual kind/crate/index or
explicit non-definition unknown. Make the prior use-resolution helper generic
over Res's local-ID parameter to support Res<!>, without changing its earlier
HIR behavior or packet. Visibility::Public is null; Restricted(ModId) uses its
actual typed module DefId. No path or alias-derived identity.

Project ordered Single/Glob/ExternCrate reexport DefIds with actual matching
use/extern_crate kinds; MacroUse/MacroExport retain explicit null gaps. Enforce
<=16chain entries, <=1024total child records including ambiguity sides,
<=128total ambiguous pairs, <=512KiB serialized binding/whole output bytes.
Sort full canonical binding and ambiguity encodings; reject equal encodings
or identical ambiguity sides instead of deduplicating erased hygiene.
Collect the nested complete use/extern/inventory snapshot after module
traversal so loaded crates reflect all actual queries in this same TyCtxt.
Exact canonical VER35bi bytes; IDs stay local to this snapshot. Unsupported
name/shape/duplicate/target maps to new14 with fixed "ver35 module projection
unsupported" stderr; module/binding/ambiguity/chain/byte budget maps to15
with fixed "ver35 module projection budget exceeded". Neither writes an
artifact. Prior definition-kind/premise/compiler failures keep their statuses.

## Fixed application and actual controls

New ver35_module_probe first passes all30 native use fixture frames, re-admits
the underlying four native identities/ELF plus loader and use coordinator IDs,
then uses the same executable/full tools for six isolated fixed roots:

- valid: reuse the harmless no_std tuple/nested/glob/core-macro fixture with
  a primitive import Byte. Require root children table, distinct local tuple
  type/constructor identities, actual core module/macro targets, a private
  local module restricted to root, known single/glob/extern reexport chains,
  and Byte's explicit unknown target in its known type namespace.
- std: harmless aliased std::fs import, require actual external std module
  target, not an alias or textual path inference; no host calls.
- ambiguous: two harmless modules publicly glob-reexport distinct functions
  with the same name; suppress only fixture warning noise. Retain both actual
  local value targets and distinct IDs in the root ambiguity table.
- unsupported: harmless Unicode function name, exact14 refusal.
- budget:257fixed empty modules, exact15 refusal before a large artifact.
- type-error: unrelated mismatched return type, compiler1 with structured root
  E0308 and no artifact, not prose/child/rendered diagnostic evidence.

Profiles module-valid/std/ambiguous/unsupported/budget/type-error are explicit
transport cases. Re-admit successful raw streams through the pure receiver,
check intended finite observations, compare full tools, and require scoped
cleanup. No caller source/report/profile override, code execution or generic
compiler entry. Native/source/tool drift or another view's success cannot
waive a refusal. Unknown prefixes and child identities remain unknown; no
claim that module tables close precise macro/hygiene/glob/cfg/dependencies or
callable effects. Source binding/origin unauthenticated, native coverage
unmeasured and capability/eligibility not evaluated.

Test with inert packets for independent identities/namespaces/visibility/
reexports/ambiguity and primitive controls, premise/native/tool/stream drift,
transport/refusal/structured-error semantics, isolation, cleanup and fixed
private CLI output. Run all VER35/registry tests, meaningful coverage, Ruff,
Rustfmt/docs/lessons/changelog, actual native compilation and36total frames,
then independent exact-head security review before push. Compare prior packet
artifacts byte-for-byte. If pinned observations contradict a premise, inspect
the pinned producer and amend the committed spec before model changes; never
erase an unknown or manufacture a passing qualification. Installed module
composition follows separately. No executable evasion payload, registry,
hardware-key/account/enrollment operation. F13 unavailable; parent #21158/
#21256/#21161/#21184/#21286. No package qualified.
