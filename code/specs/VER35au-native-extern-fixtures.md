# VER35au — Pinned resolved extern fixture production

#21263 follows the independent VER35at receiver under #21262/#21256/#21161.
Reuse the same trusted definition/MIR/source-map driver, build and isolated
runtime. No installed input, general backend or policy approval in this slice.

## Closed native projection

Add only extern-fixture: crate ver35_definition_fixture,
/input/extern-fixture.rs and /out/extern-projection.json, with the existing
edition2021/rlib/emit-metadata/sysroot/opt-level0/debuginfo0/panic-abort flags.
Output::Externs selects explicit SHA256 source configuration; other contexts
retain their reviewed settings, including the deliberate source MD5 control.
No caller paths/flags/algorithm selector or candidate execution.

Collect bounded local definition IDs first; preserve existing definition-
budget6 if more than4096. For every DefKind::ExternCrate, require a HIR
Node::Item/ItemKind::ExternCrate. Extract original.unwrap_or(ident.name) and
the local ident separately, using bounded ASCII identifiers from VER35at.
tcx.extern_mod_stmt_cnum(local) supplies the resolved CrateNum:

- declared self accepts only None or LOCAL_CRATE and records local-self/0;
- another declaration with a nonlocal CrateNum records external;
- None records unresolved, never a guessed name or silently omitted row;
- another declaration resolving LOCAL_CRATE is unsupported.

After those queries, enumerate tcx.crates(()) as the complete loaded external
crate table for this snapshot. Require positive unique indices, bounded
ASCII names and distinct stable_crate_id values, retaining unbound entries.
Sort by index; preserve real tcx.crate_name separately from aliases. Stable
IDs use checked lowercase16hex from the compiler's64-bit ID, not a crypto
claim. Keep the full existing inventory(tcx, crate_name) object after queries;
do not strip unsupported/non-callable/use rows. An index/scope mismatch must
be refused by the independent receiver, never repaired by dropping entries.

Emit exactly VER35at fixed-fixture canonical JSON+LF, with sorted bindings and
all constant/ASCII-identifier/hex/integer/null fields. Remove only the nested
inventory's one terminal LF when embedding its object. Build the whole
<=512KiB record before writing. Existing definition/MIR/source-map schemas,
contexts and native premises remain compatible. New failures are:

- exit9 and exact `ver35 extern projection unsupported\n` for unrepresented
  names/HIR/local-self/identity context, no artifact;
- exit10 and exact `ver35 extern projection budget exceeded\n` for more than
  1024 loaded crates, no artifact. Existing overall definition bound remains6.

Packet-format/size inconsistencies remain generic premise4, type failure1.
No actual loaded-crate-budget or unknown-resolver branch coverage is claimed
without a real premise; native full branch coverage remains unmeasured.

## Prior native premises plus three roots

New probe_extern_driver accepts only existing trusted toolchain/metadata/
support/source pins and optional Docker. First run probe_source_map's fourteen
frames, recover/re-admit the exact native artifact, nested driver identities
and ELF projection, then reuse unchanged bytes/full matching runtime tools:

1. valid: no_std; explicit alloc as heap, std as benign and self as local;
   public struct/functions use those aliases without host operations. Compiler
   injection supplies core. Independently decode the exact packet through
   VER35at and require actual (declared,alias,resolved) triples for core/core/
   core, alloc/heap/alloc and std/benign/std; local self/local/0; zero unresolved.
2. unsupported: fixed Unicode std alias, which Rust can compile but this
   bounded wire cannot represent. Require9, exact message/no artifact. Only
   representational warning lints may be silenced in this private fixture;
   do not weaken unsafe/analysis/container policy or the ASCII guard.
3. type-error: fixed E0308 source, require1/E0308/no stdout/artifact.

Each uses a separate owned offline/nonroot/read-only/no-host-mount root,
existing reservations/path/collision/tool limits, ordinary1MiB/512KiB frames
and verified scoped teardown. No input code executes. The positive frame is
bounded nonempty successful transport only; independent decoding and explicit
finite obligations are mandatory before retaining a result. Caller cannot
provide source overrides. Any identity/tool/context/control/cleanup mismatch
refuses. Seventeen total frames include fourteen prior premises plus three.

Return partial ver35-extern-fixture-diagnostic-v1 with retained prior premises,
native/source/packet/output/tool/image/invocation/script identities and raw
streams kept local. All capability/eligibility/semantic/build-receipt states
stay not-evaluated/not-established/not-authenticated. Known std counts do not
approve a policy or prove installed behavior; unresolved data remains visible.

## Acceptance and limits

Actual pinned build/seventeen-frame run, original prior fixture compatibility,
standard-library-only lifecycle/receiver/alias/identity/control/cleanup tests,
meaningful Python coverage, Rustfmt/Ruff/docs/registry/changelog/lessons and
independent read-only review before warehouse push/PR. Native coverage and
unexercised loaded-count/unresolved branches remain explicit.

Installed import composition, known-std rejection policy, source/module/use/
cfg/dependency/body/instance/dispatch/allocator/sink/native effects, evidence
truth/provenance and owner approval remain separate. F13 stays unavailable;
no registry, hardware-key/enrollment/account operation.
