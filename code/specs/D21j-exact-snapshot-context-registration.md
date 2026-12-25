# D21j — Exact once-only snapshot context registration

Work item #22043 under #22032/#22033. Commit before tests and code. Build on
approved D21i/D21h in the existing registry owner, refreshed from actual main
9289dca7deaf9f54a23ae6d54e98e17bd51de8e0. Generated context/guard emission and
consumer activation remain separate blocked work. A context object is no grant.

## Fixed additive API and private identities

The privileged `/host` entry adds exactly
`registerSnapshotContext(issuer: unknown, context: unknown, handle: unknown,
binding: unknown): void`, requiring four supplied arguments. Root adds exactly
`verifySnapshotReadContext(handle: unknown, context: unknown):
SnapshotGrantRecord | undefined`, requiring two supplied arguments. Existing
binding verification, issue/read/close, constructor and fixed diagnostics remain.
Root runtime exports are the two verification functions; host runtime exports
are the memory issuer constructor and registration. No public context factory,
provider/backend option, caller verifier, parallel owner, service or name lookup.

Store a private WeakMap context identity to the same ReaderRecord; retain each
record's owning IssuerRecord and registered context. No structural fields,
labels, digests, getters, prototypes or proxy traps establish identity.

## Registration order, atomicity and lifetime

Check arity first: InvalidRequest. Unknown/non-object issuer: Denied. Then
require context a non-null object (functions are invalid): InvalidRequest. Treat
it only as an opaque WeakMap key, with no field/prototype/descriptor inspection.
Generated normal contexts will be frozen/null-prototype; shape grants nothing.
Wrong/foreign/forged handle or binding, or pair not owned by this actual issuer:
Denied. Both context and pair must be unregistered. Pair must be unused/live:
no pending read, terminal error, logical close, cleanup promise, EOF or advanced
cursor; both remaining counters equal the original child allocations. Otherwise
Denied. Invalid pre-debit requests and pre-debit budget refusals leave a fresh
pair eligible; any accepted reservation makes it used before source completion.

Only after every check, set both associations atomically without callbacks.
Return undefined; issue nothing, perform no source/construction/cleanup work,
debit/refund no budget. Every refusal uses existing fixed SnapshotRegistryError
diagnostics and changes neither side nor source/cursor/budget/lifetime state.
An existing wrong association must fail rather than silently be accepted.
A reachable context/pair can never rebind, including after close, EOF, terminal
error or cleanup failure. New context requires a fresh pair/allocation.

Verification selects the expected record privately from context and requires
the same actual handle record and live state. Wrong arity, primitive, unknown,
clone/proxy/revoked-proxy/foreign or mismatched identities return undefined
without reading candidate fields/methods. It cannot mint/register/widen/mutate.
Consistent with existing binding verification, a registered pair remains
verifiable during pending work, after ordinary reads/EOF or budget exhaustion;
terminal error and logical close refuse. Association remains non-rebindable.

Keep intact-realm assumption, sim origin, 64 lifetime slots, full child budget
reservation/no refunds, request-before-Busy, sticky EOF debit and cleanup-Io
behavior. No cross-realm/worker/serialization or duplicate-copy compatibility.
Constructing contexts is ordinary heap allocation, not issuer authority or a
process-wide memory-quota guarantee.

## Tests first and validation

Add direct identity tests before code: exact metadata, independent consumers,
unknown/clone/proxy/revoked/getter objects without callbacks, wrong issuer/
handle/binding/replay, exact arity/error order, and failed registration followed
by valid pairing proving no side changed. Source counters remain unchanged.
Invalid pre-debit calls stay eligible. Accepted/held reads, EOF, terminal error,
close and cleanup failure cannot become newly registered. Existing associations
never rebind after liveness expires. Root allocation/64-slot behavior unchanged.
No import/global/env/limit mutation. Use existing explicit controlled sources.

Extend actual offline packed-tarball checks: exact source/shipped metadata and
module graph, actual two unpacked compiled registry copies, own registration
works, cross-copy issuer/handle/binding/context cannot register or verify. A
separately allocated context in one registry stays unregistered until paired
with its own fresh issued handle. This is not the generated-context-module copy
proof; that requires the later emitter. Preserve exact five runtime modules
and zero runtime dependencies.

Raise only package version to 0.2.0 and its own lockfile records; preserve two
exact dev pins. No catalog/binding schema/generated type/boundary/BUILD change.
Preserve every other package/schema/manifest/allowance byte. Run fresh production
build, all unit/actual-pack tests and meaningful library coverage, taxonomy/
portability/compiler metadata, scoped policy, docs/lessons/lint/whitespace and
independent exact-head review. Verify a private bundle and restore the borrowed
checkout. Fresh main integration and a free slot precede a delivery PR.

## Remaining independent blockers

Issuer authority remains trusted program composition; registration cannot
authenticate original requirements/catalog/binding/policy/source wiring.
Generated factory/embedded metadata comparison, deterministic drift rules,
source/compiled/import/dispatch/effect closure and CI freshness remain
#22032/#21161. Export maps alone are not a sandbox; hostile ambient escapes
need independent analysis plus enforced runtime confinement.

No native/browser acquisition, complete effects, source/evidence authentication,
Warrant/F13/hardware approval, registry publication or package qualification.
No Rust SDK/native candidate/container/private actual evidence execution.


## Current-main dependency and preservation boundary

This warehouse delivery builds on independently reviewed D21i context-design
head `80b2c53d94c88a54fc7362794bdf68ac3aa87433`, whose base is actual merged
memory-registry main `646773b4a91aa4873310bf5f1478f91882e00c21`. D21i remains a
separate pending main PR; a warehouse dependency is not main availability.
All nineteen registry and twenty-one generator prerequisites match the original
D21j feature base. Preserve the current D21f/D21i delivery appendices unchanged.

Retain the reviewed normative contract from
`2d1d3e0079c9fa1717c6c3cacd6732eeed57205a` with one explicit factual correction:
the package has two exact development pins, `@types/node`24.19.2 and TypeScript
5.9.3, not three. Their values, empty runtime dependencies and source/shipped
metadata remain unchanged. This correction adds no dependency or authority.

Commit this contract before original context/packed controls and a genuine
missing-export red, then import the reviewed runtime identities. Preserve all
unchanged v1 source/tests. For the shared workflow lesson, keep its complete
current-main prefix and append only the original six-line D21j note; do not
import an unrelated five-line historical before-image difference. Two separate
workflow lessons record this preflight and the corrected exact-path read.

Registration remains trusted memory composition, not authenticated source or
policy selection. No emitter/consumer activation, native/browser confinement,
complete effects, origin, Warrant, F8/F13 or release qualification is added.

### Main delivery after guard-context merge

This delivery integrates actual main after the D21i guard-context design merged.
The selected registration shelf is `9e40ca12ddb8b95cd9fcff6bcf21bc8a82d4a231`;
the observed main is `aade1bf9c6a873fab2b99dbaf35edfaac198c68b`. The normal
integration retains both histories. All 52 incoming paths retain main's exact
Git modes and blobs; unrelated CI, policy, native, and other package changes
are inherited without being executed or presented as registration evidence.

The registration implementation, tests, package metadata, and complete prior
124-line specification remain identical to the reviewed shelf. The scoped
production build, ordinary unit tests, and actual packed-package duplicate-copy
checks must pass against this committed delivery head. Registration still
associates exactly one issuer-owned, fresh unused pair with one opaque context;
it grants no new resource authority and permanently refuses rebinding.

Generated guards and consumer adoption remain later work. Passing these checks
does not establish source, compiled graph, instance, effect, authenticated
origin, native sandbox, hostile-realm, F8, F13, or release qualification.
