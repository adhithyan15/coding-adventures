# VER35z — Installed compiler MIR capture

Work item #21230 under #21161/#21184. The current lexical analyzer does not
establish trait/callback/macro/type/dependency closure. Obtain compiler-lowered
diagnostic input from the admitted installed codec before designing a stronger
semantic checker. This increment certifies no effects or package eligibility.

Extend the existing fixed Rust1.100/x86_64 compiler lifecycle with exactly two
MIR profiles: mir-valid reads the existing harmless wrapping-add fixture and
writes /out/fixture.mir; installed-codec-mir reads /input/codec/src/lib.rs and
writes /out/codec.mir. Keep edition2021, crate type rlib, explicit sysroot,
host-target profile and all codegen/cfg settings identical to the corresponding
existing rlib compilation. Only emission mode and output path change; installed
crate name remains wasm_leb128. No Cargo, build scripts, arbitrary source/flags,
proc-macro loading, native linking or produced-program execution is introduced.

Provide a candidate-free fixed MIR selftest and a separate installed entry.
The installed entry validates external package/version/source expectations and
composes the existing archive/Git/export admission before any compiler tools.
Retain immutable admitted member bytes, never re-open the artifact after
admission. In one session stage the admitted members plus only the fixed valid
fixture, reserving both input bytes/file counts before tool snapshots. Run
mir-valid successfully before installed-codec-mir. Record both exact outputs,
fixed invocations, tool snapshots, image, external expectations and archive,
declaration and every installed member identity. A dirty checkout is irrelevant.

Reuse the offline nonroot, read-only, no-network/capability/host-mount roots,
bounded noexec tmpfs and all existing command/deadline/resource/owned-cleanup
rules. Do not widen frame limits: transport1MiB and aggregate decoded512KiB.
Require exit0, empty diagnostic streams, nonempty strict UTF-8 MIR with the
pinned compiler's human-consumer warning prefix, final LF and no other ASCII
control bytes except tab/LF. Framing/encoding checks are diagnostic sanity,
never a parser, full item inventory or semantic validity predicate. Missing,
oversized, nontext or unexpected output refuses; no fallback emission profile.

Keep eligibility and capability verdict not-evaluated, build receipt
not-authenticated and semantic completeness not-established. MIR text is
explicitly unstable compiler-human-readable data. Pretty-printed function,
trait, local and dependency paths are not unique definition identities and
cannot mint authority. Structured compiler interfaces and real definition
identities, dispatch/callback/type/config/dependency closure, generated
interfaces, source-to-binary correctness, authenticated compiler/runtime closure,
independent declared/static/observed agreement, Warrant/evidence/policy and
artifact-bound owner approval remain separate required work. Observation of a
compiler result cannot authenticate its producer.

Acceptance: harmless real Git/archive fixtures and fake compiler lifecycle
controls cover exact staging and input reservations; source/context drift
before build tools; closed profiles/emit/crate/output settings; UTF-8/control/
header/newline/size/status failures; fixed-positive-before-installed ordering;
image and container cleanup on failures; unqualified CLI records. Run the live
fixed and admitted installed diagnostic where prerequisites exist, retaining
actual bytes locally. Run clean-interpreter tests, coverage, lint, docs/lessons
and mandatory independent security review before pushing. Future CAS02 static
objects require a separately reviewed profile, not silent expansion of the
seven-role diagnostic store. F13 unavailable. No registry/account/key operation.
