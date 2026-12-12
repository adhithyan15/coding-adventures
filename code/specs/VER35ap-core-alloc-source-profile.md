# VER35ap — Generated empty-capability source/export closure

#21255 blocks VER35an/#21250 and VER35ao/#21254. Actual certificate verification
requires canonical src/capabilities.rs, absent from the pilot's old source and
export profile. Emitting a label or scanning source is not verification. Reuse
the existing manifest-driven generator; do not bypass the checker or hand-edit
digests. This remains a lexical/construction prerequisite, not full authority.

## Generated source and private linking

For the unchanged explicit empty declaration, the existing Rust generator
already emits core-compatible PureCapabilities with no imports, dependencies,
host methods or backend. Generate that exact file through --generate-module.
Keep its canonical bytes unmodified; the legacy `proved` comment is not a new
proof or qualification claim. Parent forbid(unsafe_code) and generated inner
deny are compatible under the pinned compiler; no unsafe allowance is needed.

Link `mod capabilities;` privately in lib.rs. A private anonymous constant of
the generated PureCapabilities type references the unit witness so it is
compiled without an unused-type allowance or new public codec API. No runtime
grant or capability provider is created. The witness alone cannot enforce
effects or supply scoped host interfaces; the pure library accepts no host
grant, and existing allocator/sink/implicit dependency limits remain open.

Add src/capabilities.rs to the exact Cargo include list. Keep version0.2.0,
edition2021, rust-version1.83, no runtime/build dependencies/hooks/features and
the original validation-only monorepo targets. Run generation/check-module
before actual emit-cert/verify-cert; verify against the same final source.
The v1 certificate excludes exactly this generated file from source_digest
and checks its deterministic manifest correspondence separately. That design
does not prove actual compiler linking or complete effects in general.

## Explicit closed source profiles

Keep the legacy public APIs and13-file selected tuple unchanged, including
their rejection of unknown metadata. Withdraw VER35an's initial prototype
optional MSRV extension to the legacy profile: the new generated closure gets
its own explicit entry points instead of candidate-selected extra paths.

Add CORE_ALLOC_SELECTED, exactly the legacy13 names plus
src/capabilities.rs immediately after src/lib.rs. Public
check_core_alloc_export mirrors check_codec_export but fixes this14-source/
17-archive-member profile and requires exact rust-version="1.83". Legacy
check_codec_export retains its existing signature/behavior and absent MSRV.
Both share private bounded logic, not arbitrary caller names or build authority.
All exact source/original/normalized metadata, target/dependency/lock/VCS,
types/bytes/count/budget and unknown-field refusals remain. Description remains
bounded source-derived documentation. Core profile includes only its explicit
module file; no glob, dynamic selection, extra dependency or fallback.

Add admit_core_alloc_source beside admit_codec_source, using the same bounded
authenticated Git traversal with the fixed14 names. The expected revision and
object database/provider are trusted caller inputs as before. No checkout,
hooks/configuration execution or arbitrary paths. Missing/symlink/submodule/
drifted selected module refuses under the core profile; legacy history still
reads only its original13 names. Public entry-point choice is trusted context,
never inferred from a candidate artifact or a record's claim of qualification.

The private installed admission assembler may add one exact-boolean core_alloc
selector, default false, checked before archive/Git tools. Only a trusted closed
application may set true to call both new core entry points. Existing public
legacy capture APIs retain their default source closure. The no_std construction
probe fixes true internally and records source_profile core-alloc-v1; callers
cannot provide a profile override. Future typed-MIR/validator core-profile
composition is separate work, not silently upgraded by this change.

## Controls, evidence and limits

Exercise both complete and mixed legacy/core file/metadata profiles, missing/
drifted/linked module, source member types and object bounds, invalid selector
types and no fallback. Pure data APIs still acquire no host services. Actual
generated-module/certificate checks must pass with canonical bytes. Original
source compilation plus a fixed private generated-type-reference control
checks this pilot's module binding; removing its module binding must refuse.
A file-exists check alone is not a general compiler source/dependency closure
proof. Log actual import/module binding analysis as a remaining qualifier.

Freeze final source, then refresh actual Warrant test/proof/effect/report and
report-only ASSURANCE producers. Repeat source-dependent checks after adding
the generated module; do not reuse the earlier no-module source hash. Preserve
not-live/unverified/unapproved states. Check MSRV/std-consumer/wasm library
compatibility, original host API/runtime/observer behavior, export/source
correspondence, isolated construction controls, lint/docs/lessons/registry,
meaningful coverage and independent review. F13 remains unavailable: full
generated host interfaces/effects/compiled-import/native coverage/provenance/
evidence/owner closure is incomplete. No registry, hardware/key/account action.
