# VER35bg — Pinned native use namespace fixture projection

#21283 continues VER35bf/#21256. Add only a closed `use-fixture` mode to
the existing pinned Rust1.100 definition driver: fixed crate
ver35_definition_fixture, source /input/use-fixture.rs, output
/out/use-projection.json. No caller flags, paths, installed package mode or
new authority. Preserve every previous mode, packet and compiler argument.
Only this new mode adds --error-format=json.

## One compiler snapshot

At after_analysis, enumerate every local DefKind::Use in local definition
order. Accept ItemKind::Use or Node::NestedUseTree; otherwise refuse. Project
Single(checked ASCII identifier <=128), Glob, Nested as the pure receiver's
single/glob/nested records. Read named PerNS type_ns,value_ns,macro_ns fields
explicitly; do not depend on iteration order. None maps to absent; a present
Res::Def maps to the actual local/external crate/index and exhaustive pinned
kind tag; any other present Res maps to explicit unknown. Unknown never means
absence or permission. Local targets cross-check the nested inventory through
the independent receiver. Static, macro and test_binder_constraints external
targets use the existing closed extra tags; target details remain unprojected.

Produce the nested complete extern/inventory projection after traversing use
resolutions, keeping loaded crate identities from this same TyCtxt. Emit exact
canonical VER35bf bytes, <=512KiB, <=1024 use records and existing <=4096 local
definitions. Incrementally bound output; do not collect arbitrary names/source
or expose compiler debug values. No cross-invocation ID joins. Unsupported use
shape/identifier maps to new status12 and fixed "ver35 use projection
unsupported" stderr; use count/byte budget maps to status13 and fixed
"ver35 use projection budget exceeded". Neither refusal writes an artifact.
Other prior refusal statuses remain unchanged; ordinary compilation failure
does not become a projected result.

## Fixed application controls

New ver35_use_probe application first passes all24 prior confined-loader/native
premise frames, re-admits native ELF bytes and every prior driver identity,
then runs six closed roots using that exact executable and complete tool
context. No generic source override or execution of input code. Sources:

- valid no_std fixture with core module alias, local tuple struct imported in
  distinct type/value namespaces, nested item imports, a glob prefix and an
  imported core macro. Verify actual intended identities/kinds independently.
- std fixture adds a harmless benignly aliased std module import; verify actual
  external crate name std rather than inferring from spelling. No host access.
- primitive import fixture requires a present non-definition resolution to
  remain unknown; it must not be silently dropped or transformed into a Def.
- unsupported ASCII policy fixture uses a harmless Unicode alias, status12.
- budget fixture contains1025 fixed module imports, status13.
- unrelated type-error fixture returns compiler1 with structured root E0308
  and no artifact. Prose or child/rendered diagnostic text is insufficient.

Pinned native observation corrected an initial coordinator assumption before
changing its model: the successful valid source has six unknown slots, all
three slots in one compiler-injected prelude glob and all three in one nested
container. Require exactly these two all-unknown container shapes (one glob,
one nested), retaining every unknown. The primitive control adds exactly one
unknown type slot at Byte; unknown single bindings elsewhere still refuse the
fixed premise. A successful compilation does not close these prefix gaps.
The native mapping and pure receiver are unchanged: no present resolution is
changed to absent, inferred from spelling or accepted as an effects pass.
Pinned lowering maps glob/nested full resolutions through in_namespace; the
projected non-definition cases remain unknown rather than inventing targets.

Profiles use-valid/use-std/use-unknown/use-unsupported/use-budget/use-type-error
are explicit compiler transport entries, same isolated root and bounded frame
admission. Re-admit each successful raw artifact through _stream and the pure
VER35bf receiver; compare full runtime tool context and required finite
observations. Re-admit the outer loader coordinator's driver identity too.
Retain raw frames locally only. Report fixed counts/identities and limitations:
producer origin unauthenticated; source/dependency/semantic closure not
established; use-tree edges, glob members, callable effects not projected;
capability verdict and eligibility not evaluated. Zero unknowns is no proof.

First verify pinned API and actual harmless controls. If native observations
require a different represented shape, amend the committed spec before model
changes; do not weaken a gate to manufacture a pass. Tests use inert packets
for intended identity/namespace gaps, full premise/native/stream/tool drift,
transport statuses/diagnostics, isolation, cleanup and fixed CLI refusals.
Run meaningful coverage, all VER35 and registry tests, Ruff, Rustfmt, actual
native compilation and30 total frames, docs/changelog and independent read-only
security review before push. Native producer coverage stays unmeasured.

Installed composition and compiled module/cfg/dependency/body/allocator/effect/
consumer-build-context/owner/origin closure remain separate backlog items.
F13 unavailable. No qualification, executable evasion payload, registry,
hardware-key, enrollment or account operation. Parent #21158/#21161/#21184.
