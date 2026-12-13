# VER35dj — Reuse Kiln byte ports without promoting fixture audits to Rust authority

Design contract under #21369/#21161/#21276/#21158, before any consumer or SDK
adoption code. This document changes no executor, receipt decoder, schema,
profile, limits, action/cache semantics or release decision. The selected pilot
remains rust/wasm-leb128; F13 and release qualification remain unavailable.
Track implementation work in those issues, not a mutable status table here.

## Existing boundaries to preserve

The source baseline is KILN11 main4d78a994936da227e656ebc37f42aacf8144227f.
Its [snapshot contract](KILN11-native-snapshot-receipts.md) associates owned
phase-entry facts with `kiln.native-run.v2` / `kiln.native-snapshot.v1` and the
closed `linux-amd64-static-owned-snapshot/1` fixture profile. That association
is a trusted producer assertion, not authenticated origin, fresh execution,
continuous read observation, an action key or a capability verdict.

| Existing role | Consumer obligation for the Rust pilot |
| --- | --- |
| Raw frozen BUILD and closed expanded plan | Retain exact owned bytes/semantics; a source revision or snapshot digest cannot reconstruct either preimage. |
| Selected original sources and phase modes | Match the actual package/source-set bytes and creation modes. Include every consumer-context source/dependency selected by the future adapter; a finite source list does not establish loader completeness. |
| Staged static runner/tools | Preserve executable-byte identity and actual mode. This does not admit Rust's dynamic compiler, sysroot, metadata, support or OS loader closure. |
| Ordered effective argv, cwd, sealed config | Match the actual handoff values, full environment and roots. Hashes of private random paths are run-local identities, not normalized reusable action identities. |
| Original build products transferred before tests | Match retained original bytes/identities/modes, not writable test copies or reopened final paths. |
| Successful test/quiescence/cleanup/publication | Require every normative lifecycle step. A complete-looking receipt or partial export is not execution success. |
| Snapshot and receipt digests | Bind exact canonical bytes and roles only. Authenticate origin/freshness through separately qualified evidence; never infer truth from a matching digest. |

The existing Python application
[execute/store_products](../programs/go/kiln/ci/declared_package.py) explicitly
admits only v1 and publishes unchanged `kiln-pilot-products/2`. It does not
request `--receipt-version 2`. No fallback or accidental acceptance of new
fields may replace that contract. A separately named/versioned consumer entry
must precede any v2 adoption; it must explicitly request v2 and refuse v1 or
an unsupported profile rather than retry another version/executor/provider.

## Admission before any product use

A future portable consumer receives bounded immutable original receipt bytes
and explicit expected facts from its caller's owned source/build/handoff.
It receives no host path, descriptor, environment lookup, process handle,
report override or default backend. Expected facts are trusted caller input,
not independently observed merely because they match a receipt.

Require exit zero and one complete canonical v2 receipt, exact closed field
sets/order/types/UTF-8/escaping/final LF, requested static profile/platform/
package/target, all KILN11 count/resource/cross-reference constraints, and an
independently recomputed canonical standalone snapshot identity. Recompute
plan/effective-argv preimages from exact available expected values. Do not
normalize private paths, reorder steps or accept a claimed digest when the
consumer lacks the preimage needed for its stated check. Preserve this lack
as unavailable/refused for that check. Never call it a verified full context.

Reuse [KILN08](KILN08-verified-output-cas.md)'s existing bounded output source,
`store_outputs`, and injected `nativeOutputSink`, and [CAS02](CAS02-reusable-verified-object-store.md)
`VerifiedCAS.put/get` through explicitly bound narrow ports. Logical output
names remain opaque. The application may select the existing ordinal export
adapter; the pure consumer must not open paths or construct a native backend.
Keep retained original products, exact receipt output index and per-output/
aggregate limits. Read actual original bytes, verify size/digest, insert with
no replacement, and read-verify every CAS object and consumer-owned result
record. A digest-only result, corrupt existing object or complete export
without an admitted successful run is unusable. Preserve KILN08 publication,
cancellation/cleanup/partial-file semantics; no retry, overwrite, new store,
action index, cache hit, restore, execution skip or crash guarantee is added.

Manifest-generated interfaces and runtime/static/observed capability evidence
remain separate obligations. Existing manual ports are injected bridges with
a generation gap, not generated enforcement or proof of containment. Bind and
attenuate exact resources in the application; sharing a CAS/root/provider must
not grant a package unrelated read/write/host authority.

## Dynamic SDK and Rust action adapter require a separate producer contract

Do not relabel dynamic Rust as a static fixture or raise existing32tool/64MiB
executable/256MiB executable-total/source budgets to fit it. Specify and review
managed SDK/archive acquisition, verified extraction/immutable file inventory,
compiler and target/sysroot metadata/support/LLVM/dynamic-library/OS-loader
closure, permitted initial environment/roots/argv/config, and observed runtime
read/effect boundaries under Kiln's existing program before implementation.
Tie actual staged bytes to the admitted managed archive and explicit versioned
producer profile; executable hashes alone are not managed archive identities.
Keep source-bundle manifest/member identities and production/instrumented roles
separate. Do not join numeric compiler IDs from separate invocations.

[KILN02](KILN02-key-encoding.md) schema1 tool kinds retain their exact meanings:
managed archive digest, host check output, repository-producing action key, or
optional absence. A native executable/snapshot SHA cannot be substituted for
any other role. New tool tags require its schema evolution; a native audit
record must not silently become an action/cache key. A Rust compiler-facing
adapter follows [KILN09](KILN09-go-compiler-contract-probe.md)'s explicit complete
context discipline without claiming its Go fixture or artifacts qualify Rust,
hermeticity or consumer compilation reuse.

## Qualified execution and evidence custody

Our local native ro-root mount prerequisite was observed unavailable (exit125);
namespace-only and Docker diagnostic positives do not replace exact-source
strict native acceptance. Reuse the existing hosted capable static-fixture lane.
For KILN11's exact PR head9f273a9bd83004cdd08c6d45ea141e3363229372,
[CI49081580808](https://github.com/adhithyan15/coding-adventures/actions/runs/49081580808)
reported success on Ubuntu26.04 and24.04, with final strict assertions reporting
80tests plus1required subtest passing without skips, and seven-day capture
artifacts. Job logs/artifact metadata were inspected; raw retained JSON and
private preimages were not independently reconstructed by this investigation.
Earlier assertion-unit negative annotations are distinct from that real final
assertion. Do not use synthetic assertion tests as native qualification.

A future actual consumer requires the exact-source capable lane's retained
`go test -json` stream, required captured-static-tool passing subtest, no skips,
and `KILN11_CAPTURE_VERIFIED` marker. Scope that evidence to its original static
profile. A future dynamic Rust producer needs its own separately reviewed
exact-source capable-lane tests and evidence association; this static marker
cannot qualify it. KILN11's event stream reports the fixture's in-memory recomputation;
it does not retain complete config/cwd/argv preimages for an external reader.
Define bounded private custody and public metadata separately before promising
independent reconstruction or artifact-bound approval. Hashes are not secrecy.
No upload of private SDK/source/environment/config data is authorized here.

## Reviewable follow-on acceptance

Implementation slices must specify consumer schema and dynamic SDK/producer
profile before code, preserve v1/v2 goldens and limits, and test unsupported/
mixed versions and profiles, canonical encoding, missing preimages, source/
tool/native/config/argv/phase/product mismatch, real byte reads and corrupt CAS,
partial delivery/publication and every lifecycle failure. Include complete
positive premises and actual negative injection; reject before provider/child
operations where the contract requires it. Run exact-source capable native
positives and independent observation, not an unconfined substitute.

Even a passing future byte-association consumer must keep source/metadata/
SDK/type/effect/physical-read/mapping completeness, authenticated origin,
capability verdict, release eligibility and hardware approval independent.
Warrant evidence remains separate and must bind its own checked source and
proof context; it cannot replace declared/static/observed capability evidence.
No package release claim follows from this design or an audit snapshot.
