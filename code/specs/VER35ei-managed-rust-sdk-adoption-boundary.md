# VER35ei — Managed Rust SDK adoption needs a separate producer contract

Design-only follow-up #22019 under #21369/#21161/#21276/#21158. Source baseline:
main `e00967474469a0ad57fda82e356e6db972d3ce7f`. This document specifies Rust
integration prerequisites and the next small data-only scope. It activates no
SDK, receipt consumer, request selector, plugin, cache, evidence producer or
release decision. Track implementation and mutable priorities in GitHub Issues.

## Current boundaries, checked separately

| Component | Current scope at this baseline | Consequence for the Rust pilot |
| --- | --- | --- |
| [KILN08](KILN08-verified-output-cas.md) | Retained original products, injected output sink/source and verified CAS put/get; no cache authorization. | Reuse its byte ports and publication lifecycle. Do not reconstruct evidence from writable test copies or add a release-owned store. |
| [KILN11](KILN11-native-snapshot-receipts.md) | Opt-in v2 producer assertion for `linux-amd64-static-owned-snapshot/1`. | A matching snapshot binds asserted phase-entry facts, not authenticated execution, first-instruction observation or dynamic SDK closure. |
| [KILN13](KILN13-native-action-mapping.md) / [KILN02](KILN02-key-encoding.md) | Builtin-only pure mapping; schema1 semantics3 has a narrow admitted shape. Generic key validation does not enforce that shape. | A Rust tool-bearing action cannot acquire KILN13 qualification by constructing a generic key or matching a snapshot digest. |
| [KILN14](KILN14-native-request-audit.md) | Pure producer request-audit encoder, with both phases tool-free/builtin-only. | Caller/capture agreement is consistency, not truth, freshness, tool closure or execution authority. It cannot presently represent Rust compiler steps. |
| [KILN15](KILN15-native-request-caller-assertions.md) | Private default-false selected path and caller metadata seals. CLI/public wrappers remain false. | Preserve guard ordering, ownership and lifecycle. Do not enable it, add flags or widen eligibility as part of Rust data work. |
| [KILN16](KILN16-package-sdk-distribution-bindings.md) | Proposed package-bound dotnet distribution design, explicitly not active policy/implementation authority. | Useful separation of launcher versus distribution roles; no implemented generic Rust catalog, immutable mount or trusted installation follows. |
| [KILN17](KILN17-plugin-pipeline.md) / [KILN18](KILN18-hermetic-verified-roadmap.md) | Draft plugin/steps and hermetic/capability roadmap. | Future extension points, not present plugins, generated enforcement, portable sandbox or permission to skip execution. |

The native source corroborates these separations:
`nativebuild_linux_amd64.go` keeps request selection false in
`prepareNativeRunVersion`, and `checkNativeStaticELF` rejects PT_DYNAMIC and
PT_INTERP. `internal/nativecapture/types.go` fixes the static profile/limits;
`internal/nativeaction/map.go` validates builtin-only eligibility before mapping;
`request.go` accepts typed assertions rather than observations. The selected
Python `ci/declared_package.py` still admits only its closed v1 bitset receipt.
These paths are under [Kiln](../programs/go/kiln/). No native test or SDK query
was run for this design; source inspection is not execution acceptance.

KILN02 schema1 tool roles remain distinct: optional absence, verified managed
archive, exact host check output and repository-producing action key. Neither
an executable SHA nor a snapshot SHA can substitute for another role. Existing
semantics3 is builtin-only; extending dynamic tool mapping needs a reviewed
semantics/producer contract, preserving existing vectors and schema meanings.
No new key encoding or parallel receipt framework is proposed here.

## Managed distribution before a compiler launch

A future Kiln-owned dynamic Rust profile must be separately specified/reviewed
before implementation. Initial platform support must be explicit and narrow;
Linux/amd64 static fixture acceptance does not cover arm64, macOS, Windows,
Wasm or a browser consumer. Unsupported hosts/profiles refuse without fallback.
The adoption contract must establish all of the following:

- Acquire a trusted immutable distribution manifest/archive through the existing
  managed-tool boundary. Independently establish provenance outside candidate
  source; a PR-provided digest or an installed directory cannot self-authorize.
- Verify actual archive bytes, bounded extraction and exact file/type/mode/size/
  content inventory, including absence of undeclared files, path/link handling,
  overlap and read-only/stability guarantees through execution. Record archive,
  manifest, extracted members and staged launcher as distinct identities.
- Include compiler, target/sysroot metadata and libraries, linker, LLVM tools,
  support/proc-macro/plugin inputs where allowed, dynamic libraries and OS loader
  dependencies. Unresolved dlopen/search-path/host/runtime dependencies refuse
  the corresponding completeness claim; version strings do not establish it.
- Declare closed argv, cwd, environment, loader search policy, roots, phase
  permissions and offline dependency closure. Exclude ambient user configuration,
  credentials, package caches and feeds. Every selected dependency/plugin/build
  action needs an explicit scoped authority and exact source/tool context.
- Define bounded file/population/byte/time/output budgets from reviewed workload
  and resource analysis BEFORE allocation/execution. Do not raise KILN11 limits,
  relabel dynamic executables static, or choose arbitrary larger limits merely
  because a private installation does not fit the existing fixture profile.

Staged executable identity is a member association, not installation provenance.
Before step zero, bind a stable admitted source/tool/request snapshot and enforce
its boundary. Revalidate at the stated handoffs; changed or unavailable state
refuses. A post-run comparison cannot establish what an earlier child observed.
No source/tool provisioning, download, extraction, mount or launch is authorized
by this design.

## Source, product and evidence roles cannot collapse

Keep production and instrumented build contexts separate. Bind each original
package archive/manifest/member set, generated capability interfaces, consumer
sources, compiler configuration, target/cfg/features, support/dependency closure
and invocation-local metadata namespace to its own exact inputs and outputs.
Do not join numeric compiler IDs across invocations or infer production behavior
from an instrumented binary's coverage mapping.

Retain original bytes via KILN08/CAS02, verify actual reads and readbacks, and
match expected output names/roles to exact products. A digest-only receipt,
complete-looking export, matching request or parsed report is not success.
Preserve mandatory tests, positive descendant quiescence, cancellation/deadline
decision, cleanup and commit/sink/stdout ordering, including bounded partial
publication failures. No cache hit, restore, execution skip or crash guarantee.

Required release evidence remains conjunctive and independently scoped:

- generated narrow interfaces with consumer-bound attenuation and explicit
  migration gaps; an injected bridge alone is neither generated enforcement nor
  an OS sandbox;
- independently source-bound analysis of explicit/derived/blanket traits,
  callbacks/dispatch, generated/cfg/module/import/dependency closure and host
  escapes, preserving unknowns instead of grading a partial inventory clean;
- containment and independent observation from the first instruction, with
  loader/runtime startup and negative controls included in the declared scope;
- source spans, live counter/profile extents and independently complete mapped
  code/function/effect universes, beyond common-producer JSON/LCOV agreement or
  raw NameRef selection metadata;
- exact source/artifact/tool/policy/checker/evidence origin, freshness and custody;
  ordinary byte hashes establish identity only;
- separate source/proof-bound Warrant evidence, then artifact-bound owner approval.

Absent/unresolved/not-live required evidence blocks release eligibility. Never
widen a package declaration to accommodate an observed discrepancy. The signing
UI or mobile signer can eventually approve an immutable admitted release request;
it cannot repair omitted evidence or make an untrusted producer truthful.

## Smallest next implementation scope: pure context-role data

Before a dynamic producer, specify a separately named bounded original-byte
context-role data receiver under #21161. Its next committed schema must define
exact fields, role cardinalities, canonical byte/identity rules and population/
size bounds BEFORE code; this document does not invent a wire schema implicitly.
Reuse the existing source-byte admissions and CAS02 identity types/byte ports,
not a new generic serializer, crypto scheme, object store or executor.

Inputs are immutable owned request/manifest/member/product bytes supplied
through existing narrow handoffs, with source/archive/SDK/launcher/configuration/
production/instrumented/profile/analysis/observation/proof roles kept distinct.
An application selects and read-verifies CAS bytes explicitly; the pure receiver
cannot open paths, query a tool, fetch an object or construct a backend.

It may establish bounded byte/role correspondence only. Its output must always
state data-only, unauthenticated origin and unevaluated eligibility, with each
unprovided binding/effect/completeness check explicit. It cannot mint a passing
required gate, approve a source-selected trust root or silently consume the
static KILN11/KILN14 profile as dynamic Rust. Full required preimages must be
available for every correspondence claimed; matching caller-authored digests
without their original bytes do not satisfy that check.

Controls must distinguish missing/extra/duplicate/wrong-role/stale contexts,
production versus instrumented products, invocation-local IDs, changed actual
bytes, unequal sizes/digests, malformed/over-budget input and unknown profiles.
Admit the complete request before provider calls where applicable. Use in-memory
and file-like consumer ports without imported-state/limit replacement, closed
APIs and immutable fresh private output. Functional tests qualify this data
boundary only, never a managed installation or executed evidence producer.

## Dependent acceptance and ownership

The mutable implementation backlog belongs to #22019/#21369/#21161. Separate
reviewable increments must cover the context-role schema/receiver, Kiln-owned
dynamic distribution/producer profile, narrow generated interfaces/adapters,
exact-source capable-lane producer controls, independent evidence binding and
only then any public consumer/owner approval activation. Coordinate shared Kiln
contracts through their owner; this design changes none of their normative
guards, proof premises, limits, fields, selectors or defaults.

Historical local native ro-root mounting was unavailable. This investigation
did not retry it. Namespace-only probes, Docker diagnostics, static fixture
markers and synthetic helper values cannot replace actual exact-source dynamic
native acceptance. A future capable lane must run the distinct production and
instrumented positive premises plus meaningful mismatches, denied effects,
first-instruction controls, lifecycle failures and stale/corrupt product cases
without capability skips. Retain bounded original evidence privately; public
metadata must state the exact tested scope and missing bindings. No private SDK,
source, environment, artifact or diagnostic upload is authorized here.

No new native execution, provisioning, receipt activation, store/executor/cache
adoption, registry/key/account/enrollment/F13 or package qualification operation.

## Fresh-main delivery boundary

Delivery baseline75213cceda1f287542f755fdf5bfeb6a4ef7c2d5. The original
normative contract above is retained exactly. All15referenced KILN02/08/11/
13–18/CAS02 contracts and native/consumer source-fact files are byte/mode exact
against the original baseline; this refresh introduces no source implementation
or runtime acceptance. Static-only, builtin-only, private default-false and
proposed/draft boundaries remain in force. No native/SDK/tool query was run.

Subsequent #22108 at warehouse facc92fee4101546ad605ddf30ec987330902ccc,
`code/specs/VER35eu-context-role-data.md`, supplies a separately reviewed bounded
DATA receiver with sixteen full opaque original role preimages. It is neither
part of this two-Markdown delivery nor main SDK availability. Its deliberately
small inert profile does not parse/qualify archives, distribution inventory,
configuration semantics, invocation correspondence, complete effects, consumer
enforcement or origin. Byte/hash consistency cannot qualify a managed install.
The consumer DESIGN #21286 likewise establishes no qualified context.

Delivery checks are source-reference/Git preservation, docs/lessons/shards/
whitespace and independent exact-head review. No runtime tests are needed for
these two Markdown paths. All source/trait/cfg/dependency/effect/universe and
first-instruction/origin/consumer/F8/F13 obligations remain unresolved. No
provider, selector, profile/limit increase, receipt, action key, native execution,
store/executor/cache, registry/key/account/enrollment or approval activation.

Current delivery integration is main a853b813eed7a782552dc19c7470915ac53ccb19,
after actual D21f and mapping-selection merges. All fifteen pinned SDK contract/
source references remain exact; their data/design merges establish no dynamic
producer, managed installation, execution authority or qualification. The whole
original normative prefix and original changelog remain preserved.
