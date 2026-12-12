# VER35ar — Pinned native local source-map fixture production

#21260 follows independent VER35aq/#21258 under #21256/#21161. Extend the
existing fixed definition/MIR driver and trusted build/runtime assembly; no
new compiler backend, arbitrary source selector or capability verdict.

## Fixed native modes and snapshot

Preserve all existing definition and MIR modes, flags, inventory/projection
schemas and actual premises. Add only source-fixture and source-hash-control,
both fixing crate ver35_source_fixture, /input/source-fixture.rs and the
ordinary edition2021/rlib/emit-metadata/pinned sysroot/opt-level0/debuginfo0/
panic-abort/metadata settings. No installed-source mode in this slice.

Use a closed output enum instead of independent interacting mode switches.
In the pinned Callbacks.config hook, sources select
opts.unstable_opts.src_hash_algorithm=Some(SourceFileHashAlgorithm::Sha256).
The deliberate source-hash-control mode selects Md5 instead, solely to require
the runtime guard to refuse. Other modes retain their prior configuration.
No user-supplied flags or algorithm selector. Build private API access remains
scoped to the trusted driver compilation; candidate source is never executed.

After successful analysis, inspect the actual SourceMap.files snapshot. Refuse
more than4096 slots or any local source over8MiB before output. Imported
(nonlocal cnum) slots remain unprojected indices. Local virtual names remain
unprojected indices using an exhaustive FileName match: CfgSpec, Anon,
MacroExpansion, ProcMacroSourceCode, CliCrateAttr, Custom, DocTest and InlineAsm.
Future enum variants must break the build. No wildcard analysis pass.

Local real text sources must have src, actual Sha256 src_hash kind, and exactly
the fixed /input/source-fixture.rs and /input/source_module.rs paths. Use
RealFileName.path with one DIAGNOSTICS scope; fixed args have no path remapping.
Refuse another path, missing/duplicate entry or inconsistent normalized source
length. Record original unnormalized_source_len and the actual pre-normalized
source hash. Hash the actual normalized src bytes separately using the same
compiler SHA256 implementation; VER35aq independently recomputes both hashes
from the exact original fixture bytes. Do not reopen or reconstruct original
bytes from normalized text or synthesize a raw hash from caller assertions.

Emit exactly VER35aq fixed-fixture canonical JSON+LF, source rows sorted by
fixed path, retaining actual compiler-local slot indices. All emitted strings
are closed ASCII constants/paths or compiler-generated checked lowercase64hex;
no debug names, arbitrary filenames or source contents are serialized. Build
the complete <=64KiB record before writing /out/source-map.json. Preserve the
existing result/write lifecycle. Generic compilation/premise failure remains4,
E0308 remains1; new specific refusal outcomes are:

- unsupported source/path/hash/kind/missing/duplicate: exit7, exactly
  `ver35 local source map unsupported\n`, no artifact;
- actual source-size/snapshot-count budget: exit8, exactly
  `ver35 local source map budget exceeded\n`, no artifact.

Packet-size/format inconsistencies are premise failures, not accepted budget
controls. Native full branch/enum coverage remains unmeasured; a real byte-
budget refusal does not exercise the distinct4096-slot budget branch.

## Existing premises then five separate fixed roots

New probe_source_map accepts only trusted toolchain/metadata/support/source
pin inputs and optional Docker, like probe_typed_mir. First pass all existing
native inventory and MIR premises (one build plus eight runtime controls).
Recover/re-admit exactly that native artifact, compare both retained driver
identities and ELF projection, then stage it unchanged in five separate owned
roots with complete tool snapshots matching the passed runtime/build context:

1. valid: fixed root with initial BOM/CRLF, module declaration and a formatting
   macro; fixed UTF-8 module text. SourceMap packet must match the independent
   receiver with these exact two original source byte payloads.
2. unsupported: append a fixed third-module declaration and stage its known
   source as a third file; require specific exit7/no artifact.
3. hash-control: same positive source, deliberate fixed MD5 mode; require7.
4. byte-budget: positive root padded with harmless spaces to exactly8MiB+1
   original bytes; require specific8/no artifact. No arbitrary size selector.
5. type-error: fixed E0308 source with the same module; require1/E0308/no output.

Only trusted fixture dictionaries are assembled; callers cannot provide source
bytes/paths/patches/flags. Reserve exact input/native bytes/file count before
selecting immutable tools; reuse the existing runtime-assets path/collision/
budget rules and isolated lifecycle. Existing limits remain256files/768MiB,
ordinary1MiB transport/512KiB capture and verified teardown. No host mounts or
input execution. The five new source-map cases are closed driver invocations.
The positive compiler frame only establishes successful bounded nonempty
<=64KiB transport; the application must then call VER35aq with exact fixture
sources before retaining a result. No second permissive semantic decoder.

Return partial ver35-source-map-fixture-diagnostic-v1 with fixed
capability/eligibility not-evaluated, semantic completeness not-established,
build receipt not-authenticated, original fixture identities, native/packet
identity and complete existing build/runtime/image/tool/invocation/script/
stream context. Keep detailed data local. Fourteen frames are expected: nine
prior build/premises plus five source-map roots. Any driver/tool/context drift,
wrong status/message/artifact/packet, invalid mode or unconfirmed teardown
refuses. No CAS02, publication or approval integration.

## Acceptance and remaining closure

Standard-library-only lifecycle/identity/receiver/negative controls, meaningful
coverage, actual pinned native build and fourteen frames, Rustfmt of the
touched driver, Ruff/docs/registry/changelog/lessons and independent read-only
security review precede warehouse push/PR. Keep earlier schemas/fixtures and
live outputs compatible, without weakening premises to hide an API mismatch.

This snapshot does not audit all loader/binary/future reads, establish module/
import/alias/cfg/dependency effects or an authenticated compiled output, certify
the installed codec, qualify native producer coverage or approve a release.
Installed core/alloc composition is separate #21256 work. F13 remains
unavailable. No registry, hardware-key, enrollment or account operation.
