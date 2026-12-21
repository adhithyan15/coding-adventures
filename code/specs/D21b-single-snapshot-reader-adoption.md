# D21b — Adopt a single-snapshot reader without ambient authority

Work item #22030, prerequisite to #21007/#21162. Parent [D21a](D21a-typescript-capability-lane.md)
and [VER00 §8.6.4](VER00-verified-shipping-program.md#864-libraries-take-capabilities-as-arguments).

**Status: proposed adoption contract; design only.** This document changes no
manifest/schema/catalog, generator, runtime, release gate or adopted authority.
It does not approve D21a's proposed `arg:` target semantics. Commit before any
implementation; each implementation item must first commit its own exact
machine format, bounds and rejection contract. An independently reviewed design
is not an implemented or qualified capability lane.

## 1. Reuse the shared lane and record its current gaps

At main `827cc8cce505f53829e847a8ea4f9ac3b061e359`, D21a explicitly says
specification only. Its planned `schemas/capability_operations.v1.json`, ports,
registry, sim, host and generator packages are absent. The manifest schema has
the established `fs` category / `read` action and a nonempty target string;
string/schema acceptance does not establish consumer binding semantics.

D21a §5.1 groups directory-oriented `stat/readFile/open/realpath/readlink` under
`fs:read`. That broad method set is unnecessary for an already selected single
resource. The `single-snapshot-read-v1` profile proposed here is an explicitly
reviewed smaller operation contract, not a new category/action, an inferred
file-versus-directory rule or permission to reinterpret all existing manifests.
Directory profiles keep their own contract and qualification. Unknown versions,
profiles, category/action combinations, target forms and budget fields refuse.
No broad fallback, implicit native adapter or caller-defined operation mapping.

Use the shared catalog location already named by D21a and its TypeScript-first
implementation lane. Other generators may consume the same reviewed data, but
that does not qualify their language-specific outputs. Do not add a second
VER35-local catalog, generator, issuer/store or mutable authored passing receipt.

## 2. One already selected resource, no lookup surface

A library requires an opaque, sealed read capability for one resource. The
trusted program boundary supplies a grant already attenuated to that resource,
this profile and its budgets. Construction requires an explicit provider and
valid trusted binding; absence fails before any provider operation. The library
cannot select a path, issue a handle, inspect/recover a parent grant, choose a
backend, turn on a global permission or substitute a verifier through an option.

The binding distinguishes the requirement, the program's authorized resource,
and the delegated intersection. A wider program grant is narrowed before
calling the library. A directly supplied broader-action/directory grant is
rejected, rather than trusted because it has a read-shaped method. The guard
uses the issuer's private trusted record; properties/getters on a caller object
cannot establish actions, resource, origin, budget, profile or provenance.

Logical resource identity is separate from native paths/descriptors and from
byte identity. A browser Blob or a memory snapshot can satisfy the same byte
contract without knowing an OS filename. Do not treat a content digest as
permission, an issuer identity or authenticated provenance. The shared binding
schema must define concrete scope and any reserved parameter target semantics
before implementation can accept them; this design alone activates none.
D21a's `arg:<name>` extension and program/library pairing remain a distinct
reviewed schema/catalog adoption prerequisite, never arbitrary caller strings.

The generated consumer surface has only sequential `read(requestedBytes)` and
`close()`. No path argument, open/list/stat/realpath/readlink/write/delete,
network, process, environment, native object, parent accessor or public mint.
The library's generated module exports types only; any required guard is a
separate authority-free generated unit as in D21a. A type cast is not a seal.

## 3. Snapshot bytes, progress, budgets and lifetime

The source is a finite immutable byte snapshot for the handle's lifetime. Its
selection and byte identity are bound at the trusted boundary; the library sees
bytes, not a live filesystem namespace. Each delegated reader has an independent
cursor, remaining budgets and closed state, even if immutable backing bytes
are shared. Input and returned buffer mutation must not alter the retained
snapshot or another reader's future result.

The result is bytes plus an explicit EOF observation. Positive short reads are
valid and do not imply EOF. Zero bytes with EOF is valid, including an empty
snapshot; zero bytes without EOF is an I/O contract violation, never an infinite
retry. EOF is sticky for the frozen snapshot. A complete consumer loops only
within its own fixed framing/budgets and must reject unexpected trailing bytes,
truncation or unsupported encoding according to its separately specified format.

Requested size is a positive true integer within the trusted per-read bound.
Trusted binding additionally fixes total bytes and read-attempt budgets. The
machine contract must specify all finite ceilings, integer/overflow checks,
reservation/debit rules, refund behavior and error precedence before code.
Budget/type/closed/scope validation precedes provider delegation; failed attempts
cannot acquire unbudgeted authority. No unbounded default or caller option can
increase a grant. This design does not invent executable budget values.

The shared contract defines fixed, path-free errors for invalid requests, denied
scope, closed handles, budget exhaustion, interruption, I/O and unsupported
profiles. Exact tags, partial-progress-on-error rules and canonical wire fields
belong to the next machine-format specification. No hidden retry or fallback.
`close` is idempotent; read after close refuses without provider work. Ownership
and cancellation must specify in-flight reads/close ordering before an async
adapter is admitted; an unavailable concurrency rule is a blocker, not success.

## 4. Sealing and adapters remain independently checked

Construction is sealed at the program boundary. Structural lookalikes, cloned
objects, copied brands, stale/foreign issuer handles and altered grant metadata
must fail before the provider is called. A read-only library cannot reach mint,
issue/restrict-to-wider, host or test-sim modules through its dependency closure.
No global service locator, process-wide provider, environment switch, prototype
patch, import replacement or global sentinel mutation is introduced here.

Memory/recording/denying/fault adapters are explicit test composition. Exercise
partial reads, empty/EOF/truncated data, denied/error/no-progress cases, budgets,
idempotent close, mutation isolation, independent instances and wrong/forged/
broader handles. A cast-forged path is unnecessary to operate this surface;
attempted sibling/parent/write/list authority is rejected at binding/generation,
with recording providers proving that those refusals precede delegation.

No native adapter is qualified by these memory tests. A held descriptor pins an
object, not immutable contents, and an identity check around a path operation
does not close concurrent-mutation races. D21a's cooperative Node directory
adapter remains weaker and hostile mode remains Unsupported. A native snapshot
provider must separately prove exact-resource acquisition, byte stability,
symlink/replacement/mount handling, cleanup and observed confinement on its
actual platform. Browser Blob acquisition, transport/origin and browser runtime
assumptions likewise require their own adapter tests and qualification. Do not
report an unavailable native/browser lane as passed.

## 5. F8 packaging: one closed demo artifact first

VER31 F8 checks empty dependency tables in both source and shipped manifests;
it is not satisfied merely by calling a dependency first-party. D21a's example
shared runtime imports do not yet demonstrate compliant published artifacts.
Keep F8 unchanged. The initial separate codec demo uses a single closed source
assembly and final linked artifact: exact codec, generated contract, guard,
issuer and chosen adapter sources are build inputs, not runtime registry/package
fetches. Reuse the existing source/CAS/build infrastructure and bind every source,
generator/catalog identity and the full actual compiled closure. Preserve
licenses and reviewed source provenance. The codec package itself stays pure.

Source linking is a proposed build strategy, not evidence that an existing
bundler or crate graph already meets it. Before shipping, independently inspect
both source and built artifact/manifests/import graph to show no external runtime
lookup, undeclared adapter/test-sim reachability or omitted source. Build/dev
inputs remain pinned and part of the reviewed tool closure.

In a TypeScript assembly, guard and issuer must resolve to exactly one private
registry instance within that artifact; source-text equality alone is insufficient.
A second copy has a different seal and must fail interoperability closed, with
an actual negative test. Prove one-instance resolution from the final module
graph and exact loaded identities without a process-global mutable registry or
sentinel. Never advertise automatic compatibility between independently copied
registries or separately installed libraries. Such library composition remains
blocked pending a separately reviewed packaging/identity contract. Rust/later
lane sealing has its own implementation and compilation evidence requirements.

## 6. Ordered, independently reviewable implementation work

| Order | Item | Required result |
| --- | --- | --- |
| 1 | #22031 | Exact shared machine schema/format/budgets first, then strict pure catalog admission; proposed/unavailable target semantics refuse. |
| 2 | #22032 | Deterministic narrow generated types/guard contract, drift/orphan controls and closure/source-linking checks; types alone are not authority. |
| 3 | #22033 | Specified private issuer/seal, exact-resource/budget lifecycle, explicit memory/fault composition and duplicate-instance controls. |
| 4 | #22034 / #21162 | Separate bounded codec consumer with its own framing and no ambient authority; keep codec pure. |
| 5 | #21007 and adapter follow-ups | Adopt pure CLI parsing plus explicit async read boundary; qualify native/browser providers separately. |

Each item keeps missing checks blocking and receives independent exact-head
review. This design changes no implementation, shared schema, adopted proof
premise, capability grant, enforcement or signed approval. Existing source/
complete-effect/runtime/origin handoff (#21161), declaration/static/observed
agreement, exact artifact binding and F13 remain independent release blockers.
A future local hardware-approved queue/mobile client authorizes exact validated
artifacts; a signature cannot replace these missing checks. No package is
qualified, and no registry/key/account/enrollment operation occurs here.

## 7. Standalone main delivery of this proposed design

For #22030, preserve the independently reviewed local design at
b6cb31f1b21f0b15cf91ce8bd2d1b56a6285446d, originally based on
827cc8cce505f53829e847a8ea4f9ac3b061e359. The baseline in §1 records that
historical inspection; it is not an implementation claim. This delivery starts
at actual mainc530b635a74c720c42b87e8b59c8717af0e08f41. Parent D21a, VER00
and the required-capabilities schema have identical reviewed blobs/modes.
The planned catalog/schema and TypeScript generator/registry paths are still
absent on main. The reviewed local implementation shelves do not change that
main availability fact.

Commit this delivery contract first, then retain the original root changelog
and build-recipe lesson byte/mode-exact. Exactly these three Markdown paths
are added; every source, test, configuration, dependency, schema, manifest,
runtime and CI byte remains exact current main. This append-only section
changes no normative single-snapshot/F8/identity/lifecycle requirement above.

Run document shards, lessons, whitespace and exact prefix/owned-path/parent
blob-mode/source-preservation proofs; no code tests are warranted for this
design-only delta. Fresh main and independent exact-final-head review precede
normal push, PR attachment and protected squash auto-merge. Monitor current
head, verify actual merge twice plus native CI/Books gates, normally archive
final and original shelf/fetch/prove reachability before removing ONLY the
clean owned delivery checkout. Preserve shared/user/borrowed physical checkouts.
Max two own main PRs queued; active failures/conflicts/actual merges first.
Catalog #22031 may follow this design's actual main availability.

This remains proposed architecture, not activated ports, a grant, code/effect/
source/origin or F8 proof. Native/browser acquisition, compilation/CI closure,
consumer adoption, live observation and hardware-bound F13 remain blocked.
No package execution, SDK/container/private actual evidence, registry/key/
account/enrollment/signing or release qualification operation occurs.
