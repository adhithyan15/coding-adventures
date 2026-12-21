# D21k — Deterministic snapshot context/guard artifact contract

Work item #22049 under #22032/#22033. **Design only:** no emitter, generated
runtime, consumer, schema, catalog, grant, enforcement or build integration
changes. Commit this contract before any implementation. Refine approved D21i
after D21j exact registration. Preserve existing D21d types-only format/API.
Fresh design baseline is reviewed 2d1d3e0079c9fa1717c6c3cacd6732eeed57205a,
already containing actual main 9289dca7deaf9f54a23ae6d54e98e17bd51de8e0.

## 1. Pure byte inputs and explicit unadopted output

A later implementation in the same capability-ts-generator package will add
`emitSnapshotReadGuard(manifestBytes, catalogBytes, bindingBytes)` with exactly
three arguments, and `requireSnapshotReadGuard(manifestBytes, catalogBytes,
bindingBytes, actualTypesBytes, actualContextBytes, actualGuardBytes)` with
exactly six. All parameters are native Uint8Array bytes under existing captured
ordinary-buffer admission. Re-admit original manifest/catalog/binding through
D21g every call; never accept a caller projection, parser/verifier/hash callback,
path, provider, source string, configurable bound or additional profile. Keep
existing limits/schema and input/catalog/manifest/binding refusal codes exact.
Wrong generator arity uses existing fixed input error.

Return a frozen owned record with kind `guard-artifact-data`, generatorFormat
`d21-snapshot-guard-v1`, runtimeGuard `generated-unadopted`, authorization and
eligibility both `not-evaluated`, canonicalManifest/catalog/binding strings
from admission, and a frozen ordered tuple `artifacts` of three frozen records
with only path/content. Their order and paths are fixed:

1. `src/capabilities.generated.ts`: byte-exact existing D21d type artifact for
   the same manifest/catalog; no binding comment or changed brand/type/format.
2. `src/snapshot-context.generated.ts`: fixed pure identity allocator below.
3. `src/snapshot-guard.generated.ts`: fixed read-only factory/guard below.

This DATA record is not a capability, signature, authenticated source identity,
passing effect/import analysis or adopted executable. Canonical strings show
normalized correspondence, not original raw source bytes or policy origin.
No generator operation reads files, invokes a compiler or runs generated code.

## 2. Concrete module split, no program-construction cycle

The context module imports nothing and exports only runtime
`createSnapshotContext(): object`, exactly zero supplied arguments. It allocates
a new empty frozen null-prototype object. It exports no singleton, setter,
registry/issuer/source/provider, mutable state or named context lookup. It uses
only ordinary VM intrinsics and its own fixed error helper. The function itself
is frozen. Unlimited calls create ordinary objects, never a grant or a claim
of global heap quotas. Any object key can be explicitly registered by trusted
composition under D21j; shape/frozenness itself is no authority.

The guard module imports exactly the named read-only
`verifySnapshotReadContext` from `@coding-adventures/capability-registry`, the
fixed allocator from `./snapshot-context.generated.js`, and erased SnapshotReader/
Capabilities types from `./capabilities.generated.js`. No host/private/program/
adapter/test import, require/dynamic import/eval/Function, alternate resolver,
optional verifier or fallback backend. Types are erased in emitted JS.

It exports only runtime `createSnapshotReadGuard()`, exactly zero supplied
arguments, returning a new frozen null-prototype pair with exactly context and
guard. Each invocation calls the fixed allocator for a fresh context and creates
a frozen guard function closing over that identity and fixed admitted metadata.
The returned properties are immutable; no caller-supplied context/binding/
verifier/provider or later setter can replace the captured decision. The factory
is frozen. Both wrong factory arities throw the fixed error protocol below.

This makes D21i's pure allocator and the factory that assembles its guard concrete:
only the guard module depends on read-only verification, never privileged program
construction. D21i's conceptual factory is this two-module assembly, not an
allocator that imports a program. The library must create/retain its own factory
result internally and expose only its read-only context to trusted composition.
A future consumer contract must fix its actual public API and prove that code
uses that retained guard; accepting an injected passing guard is prohibited.
No consumer API is activated by this design.

## 3. Exact guard protocol and admitted metadata comparison

The captured `guard(handle: unknown): Capabilities` accepts exactly one supplied
argument. Check arity before verification. Call only the fixed read-only verifier
with that unknown handle and captured context; do not inspect candidate fields
or invoke its read/close before verification. Undefined metadata refuses Denied.
A fixed verifier is not a public callback parameter or a caller passing receipt.

Compare the returned trusted record exactly with embedded admitted values:
kind snapshot-read-grant-v1, profile single-snapshot-read-v1, category fs,
sole action read, the exact admitted resource label, origin sim, and exact
readBytes/reservedBytes/readAttempts from the admitted selected binding. All
three limits must equal the binding, not merely fit beneath catalog ceilings.
D21g may admit lower catalog limits: the generator embeds that selected lower
binding; a different allocation, even another valid lower one, refuses Denied.
No implicit attenuation, conversion, wildcard resource or origin upgrade.

The verifier returns registry-owned frozen data. Candidate getters/proxy traps
are never a source of metadata. Under the existing intact-realm assumptions,
read fixed trusted metadata fields and compare literals; no structural caller
record, public origin tag or canonical string substitutes for private identity.
Only after actual verification and exact comparison, narrow the same unknown
handle to SnapshotReader and create a new frozen null-prototype Capabilities
bag with exactly the generated resource key pointing to that same handle.
Use an own computed/defined property, not prototype-affecting object syntax.
Do not call, clone, wrap or bind candidate methods or copy fields into a fake
handle. Successful type narrowing is not complete-effect or confinement proof.

Guard success does not reserve budget or read a source. Registered pending,
ordinary-read/EOF/budget-exhausted handles follow D21j/D21h live verification;
subsequent read operations retain Busy/EOF/budget semantics. Logical close or
terminal error refuses. A returned bag does not revive a later closed handle;
each actual operation still enforces the original handle lifecycle.

Use fresh native Error objects with name SnapshotGuardError, fixed message
`snapshot guard input is unsupported`, and an own non-writable non-enumerable
code InvalidRequest for arity or Denied for missing/mismatched authority. Expose
no raw input, label, bytes, counter, provider exception or stack-derived metadata
in messages. No exported error/mint/guard constructor or error callback. The
allocator and guard may each have a private fixed helper; no shared error module
or extra output artifact is silently introduced. No cross-realm guarantees.

## 4. Deterministic encoding and exact per-artifact drift

All three artifacts are ASCII, nonempty, at most65,536 bytes each, with exactly
one terminal LF, fixed order and no timestamps, random names or host paths.
The context file is fixed text independent of labels/prose; its header names
the guard format. Guard headers name the format/unadopted status and encode
all three canonical inputs as JSON strings in single-line comments. Escape
every non-printable/non-ASCII UTF-16 code unit as lowercase four-digit Unicode
escapes, including CR/LF/Unicode separators. Never splice caller prose into
block comments, directives, identifiers, imports, paths or executable text.
Only admitted ASCII resource label and positive safe integer binding limits
enter fixed executable slots; use exact JSON source literals for the label.

Reuse the existing generated-byte slot admission for each supplied drift file:
genuine nonempty native bytes over ordinary buffers,65,536 before copy, no
shared/detached/non-byte/proxy view or getter/iterator hook. Compare original
bytes for all three expected artifacts, in fixed tuple order. No caller path
map, orphan selection, whitespace normalization or independent partial success.
Mismatches use existing drift; defensive emitter overflow uses generated.
Return the same unadopted DATA record only after all three match.

Existing admitted input bounds keep valid outputs below the outer cap; do not
claim a fully valid maximum artifact without a witness. Test actual65,536/+1
supplied drift data, distinguishing at-cap mismatch from oversized admission.
Never lower limits or add options merely to hit a defensive output branch.

## 5. Required future implementation controls

Commit a separate implementation work item/contract before tests/code. Preserve
old catalog/JSON/byte/types/binding implementations and fixtures exactly unless
an explicit reviewed refactor is necessary. Test deterministic exact output,
canonical-equivalent input, lower selected bindings, original arities/refusals,
quoted/comment/directive/Unicode prose, genuine native byte boundaries and all
three independent drift mismatches. Output/input immutability is not authority.

Use pinned TypeScript on owned inert fixtures with fixed compiler argv/time/
output bounds, no shell. Compile positive read/close/error narrowing and real
expect-error controls for write/open/list/parent/mint/unknown resource/readonly
bag/structural fabrication. A deliberately invalid unannotated control must
fail. Prove erased type imports and actual emitted import/export/module graph,
no hidden host/mint/provider fallback, source/shipped metadata agreement and
empty generator/registry runtime dependency tables. Do not monkeypatch globals,
modules/env/host services/limits or fake a compiler result.

Future tests may run only this exact fixed freshly generated/compiled fixture
graph with existing memory issuer and owned inputs; no arbitrary supplied code
launcher or generic execution/store/provider subsystem. Test actual same-
instance factory/context/registration/guard success; two factory instances
need distinct fresh pairs and do not enable each other. Unregistered, cloned,
proxy, wrong issuer/binding/context, used/closed/terminal/replay and wrong
resource/limits refuse without caller getters or source/budget changes.

Prove two distinct boundaries separately: an actual second context-module
copy with the SAME actual registry remains unregistered until its own explicit
registration; a second entire compiled registry graph recognizes neither first
pair nor registration. Copy actual module files/graphs, not query-string
reexports that may share the same private owner. Registration of the wrong
preexisting pair makes trusted composition fail, not silently proceed.

A direct guard unit test is not proof that the actual consumer uses that guard.
Source/import/compiled/dispatch/effect/CI-freshness rules must bind actual factory,
context and registry instances plus original requirements/catalog/binding and
all build inputs before consumer activation. Keep unresolved analysis blocking.
Role-sensitive closure matters: the private registry owner necessarily contains
verification and issuer machinery; export-map or five-file reachability alone
is not proof a hostile library cannot deep-import mint or use ambient APIs.
Never weaken those rules or infer safety merely from sim origin.

## 6. Runtime resolution, delivery and remaining blockers

The fixed generated bare registry import is a real runtime dependency in the
generated graph, even though the pure generator package runtime tables stay
empty. Before any qualifying consumer ships, the reviewed closed assembly
must include the exact registry source/compiled graph with one private owner
and no external runtime resolution. A package-manager dependency or dev-only
label cannot make an unresolved runtime import satisfy F8. Specify/prove actual
bundling/source inputs in a later integration item; do not silently add runtime
dependencies to the pure generator or call these emitted files self-contained.

Actual manifest/catalog/schema/generator/binding/source/compiled/tool/CI/evidence
origin and liveness remain #21161/#22032. Registry issuance is trusted program
policy, not an authenticator of that wiring. Complete ambient/implicit/dependency
effects, independent live observation, hostile runtime confinement, native/
browser acquisition, Warrant context and hardware-approved F13 remain separate.
No signature/token/receipt system or package qualification is introduced.

Design acceptance is only this spec plus a D21i module-split clarification and
a root changelog (plus a scoped lesson for an executed mistake if required);
code/config/schema/catalog/manifest/dependency/build/CI bytes
must remain exact. Run docs/lessons/whitespace and an independent exact-head
design review, verify a private bundle and restore borrowed checkout. Reprioritize
active #22047/#22048 failures/conflicts/actual merges first; #22029 gets next
free main slot. Max two queued deliveries; fresh-main checks/review before any
design delivery. No native/SDK/container/private actual evidence, registry/key/
account/enrollment or F13 operation.


## Reviewed registration dependency and fresh-main boundary

This four-Markdown warehouse slice starts from independently reviewed
registration head `9e40ca12ddb8b95cd9fcff6bcf21bc8a82d4a231`, on actual
memory-registry main `646773b4a91aa4873310bf5f1478f91882e00c21`. Its dependency
chain still includes pending D21i PR22213; warehouse preparation does not make
that design or registration main-available. Current PR22199/22213 checks,
conflicts and actual merges interrupt this local work; max two main PRs.
Earlier baseline and delivery-priority references above describe the original
reviewed shelf, not current issue/PR state.

All twenty registry and twenty-one generator package entries are exact to the
original design base. Retain the complete normative format contract from
`ff1ba101ebb6618d1b4a435f7b9b6b1a7aacc501`. Keep the entire selected D21i text,
including its current-main delivery appendix, then append only the original
twelve-line module-split clarification. Current D21f and corrected D21j contracts
remain unchanged. Commit both normative changes before the original changelog
and scoped changelog-budget lesson.

This design adds no emitter, generated executable, guard/consumer activation,
registry API, source/build/CI/policy/dependency change or runtime authority.
Docs, exact source/segment preservation and independent exact-head design review
are the relevant checks; no runtime tests or fabricated red apply. Source/
compiled/import/effect/origin closure, native/browser confinement, Warrant,
hardware-bound F13 and release qualification remain open.

## Reviewed registration-PR and current-main warehouse context

This design preparation normally integrates reviewed registration PR #22265
head 0f3dfaca077374c34eb8eedad8faf33fd37139e4 with actual main
7201cbeaa163324c8778a8bc7af3adee4a8d3a8a at
a6d71f1db27e4de3bdfcaee0d1e5079c7a1a25be. Registration has not yet been observed merged;
its selected source is a reviewed dependency, not actual main availability.
The actual D21i design is already on main through its earlier protected merge;
only this format's twelve-line module-split refinement remains a new design
delta. Active PR #22265 and archive-budget #22301 retain priority for failures,
conflicts and actual merges within the two-main-PR limit. This is local
warehouse work, not another main PR or executable/consumer activation.

The complete reviewed format a78df08f2c2e1ba33adc316071abc81323e97997 remains this
document's exact prefix, including its full original normative contract and
historical dependency observations. Earlier pending/main references above
are historical. Preserve the full selected219-line D21i text before the exact
original twelve-line clarification, and keep original root and slug-budget
lesson mode/blob identities. Every other selected dependency path, including
all production/tests/schema/catalog/build/CI/policy bytes, remains unchanged.

The complete twenty registry and twenty-one capability-ts-generator package
entries are exact to the reviewed/original format dependency: both actual
tracked prefixes are nonempty and their individual counts/mode-blobs are
verified, not inferred from two equal partial lists. A first read-only query
selected a nonexistent guessed generator prefix and compared only twenty
entries; that incomplete observation is not a pass and is preserved separately.
Its immediately CLI-created scope-audit lesson accompanies this five-Markdown
slice. Source identities and counts do not establish authentic origin or
complete effects, and an unmerged source dependency is not main availability.

This design changes no registry API, emitter, runtime dependency, compiled
artifact, grant, consumer, native acquisition or enforcement. Bare registry
resolution remains a real generated-runtime closure obligation; actual source/
compiled/instance/dispatch/effect/tool/CI/evidence origin must be independently
qualified before adoption. Run full-view documentation/lesson/quirk/whitespace
and exact source/prefix checks, then independent exact-head design review, a
verified named bundle and shared-output custody before borrowed restoration.
No runtime test or semantic expected-red is appropriate for five Markdown
paths. Actual registration merge, free main-PR capacity and fresh integration/
checks/review remain required before delivery. Native/browser confinement,
source/effect/origin/consumer/Warrant/F8/F13 and release qualification remain
open; no source factory, candidate, private actual source/artifact, SDK, device,
key, account, signing, enrollment, registry or approval activation occurs.

## Actual registration merge and main delivery context

The registration dependency is now on main through protected PR #22265,
squash merge 84d1be669a8757f3ced3f3a62940418643857b48 from reviewed head
0f3dfaca077374c34eb8eedad8faf33fd37139e4. Two fresh PR observations and
both exact-head native CI gates confirmed that merge; all sixteen own
mode/blob entries match the reviewed registration head. Its final head and
original shelf are remotely archived, all 314 observed owned build-output
entries have verified private custody, and its clean owned worktree is removed.
These are delivery observations, not authenticated evidence origin or F8.

This design normally integrates reviewed warehouse
75debc16da6554f6c317be2d4f081312971103de with current main
383ceb83137669952f870229c10dd756ef41328c. The entire 282-line reviewed
format above remains an exact prefix, including its historical pending and
warehouse observations. Those observations describe earlier selections;
actual registration availability for this delivery is the merge above.
The complete selected 219-line D21i text remains before the original exact
twelve-line module-split clarification. Original root/slug-lesson mode/blob
identities and the private scope-audit lesson bytes remain unchanged.

All twenty registry and twenty-one capability-ts-generator entries remain
nonempty, counted individually and exact across original, reviewed,
registration, current-main and final inputs. Both runtime dependency tables
remain empty. The only five paths changed from selected main are Markdown;
all other production/test/schema/catalog/build/CI/policy mode/blobs remain
exact. No emitter, runtime dependency, generated executable, registry API,
consumer or grant is activated. The fixed bare registry import remains a real
unresolved generated-runtime closure obligation.

Full-checkout documentation shards, lessons, quirks, whitespace and complete
source/prefix preservation plus an independent exact-head design review are
the appropriate acceptance checks. No runtime test or fabricated semantic red
applies. Archive-budget PR #22301 retains priority for failures, conflicts and
actual merge; keep at most two main PRs, with protected squash auto-merge only
after the reviewed head is pushed normally and attached to this thread.
Source/compiled/instance/dispatch/effect/tool/CI/evidence origin, hostile
runtime confinement, actual consumer binding, Warrant, F8/F13 and package
qualification remain open. No source factory, private actual artifact, native
SDK, device, key, account, signing, registry or approval activation occurs.
