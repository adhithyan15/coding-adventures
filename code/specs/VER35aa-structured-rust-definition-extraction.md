# VER35aa — Structured Rust definition extraction design

Work item #21231 under #21161/#21184, following VER35z. This is an architecture
contract, not an implemented extractor, semantic checker or eligibility claim.
Implement its prerequisites in separately reviewed bounded slices.

## Decision and scope

Use the compiler's typed after_analysis callback and local definition indices
for the first inventory. Do not parse human-readable MIR into a purported
semantic certificate. The existing lexical analyzer remains a distinct layer;
its six-free-function certificate cannot establish trait/callback/dependency
closure. Neither an inventory nor a compiler hash is an effect proof.

Pin the artifact compiler Rust1.100.0, host x86_64-unknown-linux-gnu, compiler
commit 0ef1bc386059596dada8fb65b50425aab2ea637a and its matching development
component. The official release manifest is dated 2026-11-12. Reviewed API
references at that exact source revision:

- [Callbacks and run_compiler](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_driver_impl/src/lib.rs).
- [TyCtxt definition enumeration](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_middle/src/ty/context.rs).
- [Definition kinds](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_hir/src/def.rs).
- [Definition indices and crate IDs](https://github.com/rust-lang/rust/blob/0ef1bc386059596dada8fb65b50425aab2ea637a/compiler/rustc_span/src/def_id.rs).

These are private compiler APIs. Every compiler update requires explicit API,
schema, fixture and behavior review. Do not deserialize compiler memory or
Debug representations, load an arbitrary analysis plugin, or rely on a pretty
path as an identifier. Public rustc_public/bridge components are an alternative
to investigate, not an already equivalent complete semantic interface.

## Development closure and trusted driver build

The installed compiler lacks rustc-dev. Bounded inspection of the matching
official component found 255 library files; 234 metadata files total about
309MB. Adding just those metadata files to the current 81-file/534MB compiler
snapshot already reaches 315files/about843MB before native linker resources.
Copying the complete component would also import unused shared proc macros,
static libraries and source/build scripts. Do not do that.

Implement an explicit caller-pinned metadata-role catalog and descriptor-safe
snapshots, reusing VER35q identity/selection principles. Pin exact bytes, names,
compiler context and the complete selected set. The initial driver must not
require a new source proc macro, third-party dependency or compiler plugin.
If the necessary metadata/runtime closure differs from this inspected subset,
refuse and revise the profile with controls before expanding it. Official
manifest checksums and snapshot equality identify bytes; root trust, compiler
source provenance and distribution authenticity remain declared TCB premises.

A separate fixed driver-build profile may allow at most384files and1GiB total,
retaining the existing256MiB per-file limit. Reserve fixed source and all
metadata before tool selection; enforce the total again after assembly.
Do not change the existing256-file/768MiB compiler/linker/installed profiles.
Use only the fixed reviewed driver source, existing Rust/sysroot/native GNU
BFD linker policy and explicitly pinned development metadata. No Cargo or
bundled component installer/script. A fixed unstable-feature mechanism needed
to compile this trusted rustc_private driver belongs only to that build case;
it must never be inherited by installed candidate analysis or other cases.
Record the mechanism and exact invocation as part of the profile.

Build inside the existing offline, nonroot, read-only, capability-free compiler
root. Export bounded exact driver bytes without executing them on the host.
Passively project the ELF, retain source/metadata/tool/image/invocation/output
identities and verify owned cleanup. The compiler/exporter remain one identity;
this is an unauthenticated build observation. A driver snapshot hash is not
proof that its bytes implement the reviewed source.

## Constrained analysis lifecycle

A separate application assembler admits the existing exact source/export
profile before tools. Carry immutable installed member bytes, the exact built
trusted driver and its complete explicitly selected runtime closure into an
offline analysis root. Never pass a candidate path to host ldd/compiler/driver.
No candidate Cargo, build scripts, proc macros, plugin, arbitrary flags, native
linking or published-program execution. Keep target, edition, crate name,
sysroot, cfg and codegen context bound to the artifact profile. Analysis stops
after compiler analysis; it does not claim binary equivalence.

Run a harmless fixed positive fixture before installed source, with a known
explicit impl method and a builtin-derived method. Require the expected typed
definition kinds/identities before interpreting installed output. Add fixed
type-error refusal and unknown-schema/kind controls; an unrelated crash is not
a valid negative control. Input processing by the trusted driver/compiler is
within the sandbox; tests must not assume either component cannot be subverted.
Reuse finite deadlines, bounded output, noexec writable space, scoped image/
container identities and verified cleanup. Declare any additional trusted
runtime files and execution authority explicitly in its own profile.

## First structured inventory contract

Specify a closed versioned data schema before implementing the producer and
independent receiver. The initial schema covers local definitions present
after compiler analysis, including non-callable definitions. It does not claim
all callable instances, executable bodies or runtime behavior.

- The assembler binds externally expected source/archive/declaration/member,
  compiler/driver/runtime and invocation identities. Self-reported input IDs
  cannot substitute for admitted snapshots or externally expected context.
- A local definition index is an unsigned integer scoped to this exact compiler
  invocation and crate. Use a bounded contiguous, ordered, duplicate-free set
  beginning at the compiler crate root. Never compare indices across builds as
  stable identity. A stable crate ID or DefPathHash is a compiler disambiguator,
  not a cryptographic source/artifact identity or authorization token.
- Map compiler DefKind variants through an explicit versioned exhaustive table,
  including associated functions, closures, synthetic coroutine bodies,
  constructors, constants/statics, impls, fields, parameters and non-callables.
  Preserve relevant variant payloads when claiming distinctions. Unsupported
  variants refuse the profile; no Debug string or catch-all function fallback.
- Use only enumeration and supported definition-kind access initially. The
  compiler warns that some anonymous-constant definitions are incomplete and
  ordinary span/semantic queries can ICE; do not query them blindly. Explicitly
  record unsupported semantic inspection instead of skipping those entries.
- Bound inventory4096definitions and512KiB encoded, with a separately bounded
  framing/transport that does not widen existing profiles. Reject duplicate/
  extra keys, nonfinite/floating numbers, noncanonical integers, unknown states,
  nesting/size violations and incomplete/trailing output before returning data.
  Truncation or exhaustion is unavailable, never a partial complete inventory.

Both producer and receiver retain fixed diagnostic-only states: eligibility and
capability verdict not-evaluated, semantic completeness not-established, build
receipt not-authenticated. An authenticated receipt is separate future work.
No caller override, owner signature or stored JSON may upgrade these states.
The initial inventory explicitly leaves external definitions, monomorphized
instances, call edges, implicit glue, dynamic dispatch and effects unresolved.
Do not name a schema ValidatedIR or emit a proved certificate from this slice.

## Semantic work that remains

Before a future effect verdict: enumerate/resolve concrete and generic call
edges; distinguish definitions from instantiated bodies; account for trait and
function-pointer/callback dispatch, formatting sinks, builtins/macros, unsafe/
FFI/assembly/intrinsics, dependency and compiler-generated drop/panic/allocation
paths, configurations/targets/features and native/runtime boundaries. Explicit
unknowns block a qualified certificate. A finite definition inventory cannot
silently stand in for that closure or an independent analysis of the compiler.

Keep generated narrow consumer-bound interfaces, scope attenuation, static
host-API rejection, independent observed enforcement/harmless controls and
declared/static/observed agreement separate and artifact-bound. Warrant remains
its own evidence. Persist future static objects through CAS02 in a separately
reviewed profile, with full source/tool/support/policy closure and provenance
before owner approval. The existing seven-role diagnostic root is unchanged.

Acceptance for each child slice: spec-before-code history; fixed inert fixtures,
closed-set/mutation/budget/TOCTOU/context/failure/cleanup controls; meaningful
clean-interpreter and live isolated checks; lint/docs/changelog/coverage;
mandatory independent security review; bounded PR and exact-head CI monitoring.
No registry publication, key/account/enrollment or hardware-signing operation.
F13 remains unavailable until the complete baseline is implemented and checked.
