# VER35av — Installed source/import views over one immutable image

#21265 follows VER35at/au/as under #21262/#21256/#21161. Admit the core/alloc
archive, pass the tested native sequence and independently compare source and
resolved-import views over the same staged bytes. Compiler-local IDs from
separate invocations must never be joined. No capability certification.

## Closed native context

Add ExternContext::Fixture/CoreAlloc and parameterize only the reviewed
crate/profile constants used by extern_projection and its full inventory:
ver35_definition_fixture/fixed-fixture and wasm_leb128/core-alloc-v1.
Output::Externs carries this enum. extern-fixture stays unchanged; new
extern-installed fixes /input/codec/src/lib.rs, wasm_leb128, existing metadata
flags/sysroot and explicit SHA256 configuration. /out/extern-projection.json
is the only new output. No caller crate/path/profile/flag selector.

Reuse the same bounded complete HIR/resolver/loaded-table algorithm, self/
unresolved states, identifier guards, post-query inventory and canonical
packet. SourceMap/definition/MIR modes and prior fixed packets remain
compatible. Add only the closed extern-installed compiler runtime profile;
its frame is bounded successful transport, not semantic verification.

## Admission, premises and two isolated views

New capture_installed_extern_views takes expected package/version/source
revision/artifact/git_dir and trusted toolchain/metadata/support/driver-source
pins plus optional Docker. Fix core_alloc=True admission before compiler work,
retaining one immutable inspected17-member snapshot and original source context.
Caller release context is trusted, not selected from archive claims. Matching
evidence bytes do not authenticate their truth or canonical module generation.

First pass probe_extern_driver's seventeen frames. Re-admit the native artifact,
four retained top/source-map/MIR/inventory driver identities and recorded ELF
projection. Stage exactly those bytes and the original members through the
existing installed-definitions/runtime-assets assembler once. Reserve all
input/native bytes/files before tools, preserving existing bounds/paths/
collisions, ordinary frames, isolation and scoped verified cleanup.

Use one _compiler_session with exactly
(source-map-installed, extern-installed). It creates one immutable imported
image and runs two separately owned containers with the same staged members,
native/tool bytes and image identity. Original source code is analyzed only,
never executed. Complete tools must equal the passed extern fixture runtime.
Both frames/teardowns must pass before returning; no authority decision occurs
between the two transport-only frames.

Independently decode source-map-installed through VER35aq/core-alloc-v1 against
the exact admitted root/module bytes. Independently decode extern-installed
through VER35at/core-alloc-v1. A mismatch in either view refuses the report,
even if the other succeeds. This relates views by immutable input image and
tool/native/configuration context, not same compiler invocation, numeric IDs,
complete loader/cfg/dependency analysis or an authenticated source-to-output
receipt. Do not infer a joint semantic proof from matching paths/IDs.

Retain raw source/packet/native/tool/image/invocation/script/output identities
and prior premises locally. Return ver35-installed-extern-views-diagnostic-v1,
source/export matched and view_relation=same-immutable-input-image,
compiler_local_ids=not-joined; include pure source_map/extern_projection
descriptions and the shared runtime record. All capability/eligibility/semantic/
receipt states remain not-evaluated/not-established/not-authenticated.
No known-std policy approval or empty-unknown promotion is introduced.

## Acceptance and remaining work

Standard-library-only real harmless Git/archive admission, before-tools
refusals, missing/drifted modules, one-image/two-container original-byte
staging, replacement after admission, exact nested native/ELF/tool contexts,
independent source/import packet/profile/identity mutations, cleanup and
closed API/CLI controls. Measure meaningful Python coverage, run Ruff/Rustfmt,
docs/registry/changelog/lessons and independent read-only review.

Run the actual nineteen-frame sequence on the committed final core/alloc
archive: seventeen premises plus two installed views. Preserve prior fixed
source/import packet compatibility and record actual loaded/unresolved counts
without treating zero std/unknown as purity certification. Native full/count/
unknown branch coverage, complete loader/module/use/cfg/dependency/body/
instance/dispatch/allocator/sink/effect analysis, evidence/provenance and owner
approval remain open. F13 unavailable; no registry, hardware-key/account action.
