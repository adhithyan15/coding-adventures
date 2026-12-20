# D21f — Exact sealed snapshot binding and lifecycle contract

Work item #22038 under #22033/#22032. Prerequisites: D21b adoption, D21c
strict catalog admission, D21d partial type artifacts and D21e source inputs.

**Status: proposed contract only; no runtime implementation or authority.**
Commit this contract before runtime tests or code. This records one memory
lane; native/browser acquisition, generated executable guards, actual import/
artifact closure and authenticated evidence remain unavailable until their
own implementation and checks. No current manifest schema, catalog or emitted
D21d artifact changes. No package is release-qualified.

## 1. Ownership and supported profile

Reuse D21a's planned `capability-ports`, `capability-registry` and
`capability-sim` ownership. The registry alone owns sealing and read-only
verification. A consumer never imports its minting entrypoint, a host adapter
or sim. Reuse the existing strict catalog/manifest reader in the closed source
assembly rather than accepting structural lookalikes as admitted requirements
or inventing a second catalog. Keep all runtime dependency tables empty.

Only `single-snapshot-read-v1`, category `fs`, action set exactly `["read"]`,
methods exactly `["read","close"]`, target form `single-resource-label-v1`
and semantics `snapshot-sequential-reservation-v1` are supported. Close releases
this handle's lifetime; it is not a second filesystem action. The catalog's
ceilings remain 65536 bytes/read, 8388608 reserved bytes and4096 read attempts.
A smaller admitted catalog can lower those ceilings. Directory, wildcard,
path, `arg:` and other operations/profiles have no interpretation here.

## 2. Strict binding DATA is never permission

The future binding DATA receiver consumes owned native Uint8Array bytes, using
the existing strict UTF-8/duplicate-key/integer/Unicode rules. Maximum input
4096 bytes,8 container levels,256 total values plus object keys. Empty,
shared/detached buffers, non-byte views, trailing input and unknown fields refuse.
No caller object/getter, hook or arbitrary parser/verifier function is accepted.

Its exact JSON object has these fields, in this order for canonical output:

```json
{"schema":"snapshot-read-binding-v1","version":1,
 "profile":"single-snapshot-read-v1","category":"fs","actions":["read"],
 "resource":"configuration","limits":{"read_bytes":65536,
 "reserved_bytes":8388608,"read_attempts":4096}}
```

JSON input field order is immaterial; all field sets and array orders are exact.
`resource` follows the admitted manifest's ASCII resource-label grammar and
must equal that exact requirement target. Every limit is a positive true safe
integer within the admitted catalog. At trusted binding, additionally require
that it is within the authorized parent's limits;
read_bytes must be no greater than reserved_bytes. No coercion/default/infinity,
negative zero, fractional/exponent spelling or extra action. A document that
exceeds a parent's remaining allocation refuses rather than silently shrinking.

The pure receiver does not accept an alleged parent as a structural caller
object. Parent allocation and identity checks belong to the issuer's private
records at trusted binding, after metadata admission.

The receiver returns deeply frozen canonical DATA with authorization and
eligibility `not-evaluated`. It does not issue, select or authenticate a resource.
A matching label/content digest is not a resource token, grant or issuer.
Exact APIs/error codes for this pure receiver must be committed with its
implementation subitem; this contract never pretends it already exists.

## 3. Trusted resource, parent authority and attenuation

The trusted composition boundary selects one immutable memory snapshot and
captures0..8388608 bytes into an owned ordinary, non-shared byte allocation.
Validate native element kind/backing-buffer identity with captured raw
primitives before copying; caller properties, iterators and prototype changes
cannot substitute another view. Reuse the reviewed byte-admission behavior;
this zero-length-capable snapshot role needs its own explicit bound.

One issuer instance owns one opaque resource identity and one root allocation.
Identical labels or bytes in another issuer do not establish identity. Root
limits are explicit trusted configuration admitted against the catalog;
there is no unbounded default. Memory origin is permanently `sim`, assigned
by this constructor, never a caller-chosen host flag. It cannot mint a host
or browser origin. Source bytes are immutable after capture, shared only as
private immutable backing within the issuer. No filename/descriptor is exposed.

The program boundary creates the exact binding after checking the admitted
requirement and its own authorized resource token. Delegation requires that
issuer's private authority token, the matching resource and exact read action.
Library-visible code has neither token nor constructor. Copying metadata,
label, brand or method references cannot issue/restrict a grant. There is no
public free-string lookup or method for recovering a parent grant.

Minting a child allocates its full reserved_bytes and read_attempts out of
the root's remaining pool before returning the handle. Each sum uses checked
subtraction from the existing balance; allocation failure changes no balance.
Never refund allocation on short read, EOF, I/O error, cancellation or close.
This conservative rule prevents repeated child creation from refreshing root
authority. Maximum64 successful child handles per issuer lifetime; closing
one does not replenish that issuance count. Each child has its own cursor,
EOF/closed/pending state and full allocated budgets. A sibling's cursor or
close cannot change another child. No shared mutable service locator exists.

A broader trusted program authorization is attenuated before this profile is
constructed. Directly handing the read guard a broader-action/directory grant
refuses; structural read-shaped methods do not establish an intersection.
This memory lane has no API for importing such broader authority.

## 4. Seal, trusted verification context and closed assembly

The registry owns private WeakMap identities for authority, binding and handle
records. Handles, authority/binding tokens and public metadata are frozen
null-prototype objects; internal cursor/balance state is never returned.
A handle exposes only read and close. A read method is bound to its own sealed
handle and rejects a substituted receiver; copying an object or methods cannot
register another identity. A Proxy around a valid token/handle is a different
identity and refuses without running its traps. Reflection/serialization of
metadata is not minting authority.

Read-only verification uses the private record, not fields on the candidate.
It checks issuer instance, exact resource identity, requirement/profile/action
set and the specific sealed binding selected by trusted composition. It returns
a frozen metadata snapshot, never a provider, cursor, balance setter or mint.
The generated library guard obtains that expected binding through its fixed,
consumer-bound assembly module. It accepts no verifier callback, bypass flag,
origin string, parent grant or caller-selected expected-binding argument.
A token from another binding with the same label must fail this guard.

The trusted program boundary creates the binding before handing the capability
bag to the library. Its read-only generated context exports only that binding
reference; it cannot mint. The library guard imports that fixed context and the
registry's read-only entrypoint. Only the selected composition root may reach
mint/issuer/provider constructors. Exact source paths, exports and generated
module protocol require the #22032 implementation contract and closure check;
until they exist, no generated runtime guard is activated or called qualified.

D21b's no-global rule supersedes D21a's proposed Symbol.for duplicate sentinel
for this profile. Each loaded registry instance has independent private state;
a foreign instance cannot verify a handle/binding issued by the first. Test
that with two actual separately loaded compiled copies. No process-global
sentinel, shared registry, fallback interoperability or patched intrinsic.

The initial closed artifact must contain exactly one registry identity for its
authorized guard/issuer path. Prove its actual loaded module graph and compiled
closure, no external runtime resolution or excluded sim/host imports, source
identities and source/shipped empty dependency tables. A negative duplicate
copy test does not prove the positive graph's single-instance property.
Separate installed libraries, realms and workers remain unsupported for handle
transfer. These are packaging obligations, not conclusions from this document.

## 5. Async read state machine and debit precedence

read takes exactly one primitive number. The public error alphabet stays
D21d's InvalidRequest, Denied, Closed, BudgetExceeded, Busy, Interrupted, Io,
Unsupported. Errors have fixed path-free tags, no provider exception text.
Every operation returns a native Promise of the fixed outcome; refusals do
not throw caller values. The following order is normative:

1. Invalid sealed receiver/foreign binding: Denied, no argument introspection.
2. Closed or closing handle: Closed.
3. Existing in-flight read: Busy.
4. Wrong arity, non-number, non-safe/non-positive integer, negative zero or
   requested_bytes greater than the grant's read_bytes: InvalidRequest.
5. Remaining attempts less than1 or reserved bytes less than requested_bytes:
   BudgetExceeded. Failed validation does not spend budgets or call the source.
6. Atomically debit one attempt and requested_bytes, set one pending operation
   before invoking the explicitly installed source. No refund, hidden retry or
   fallback even for EOF/error/cancellation. JavaScript run-to-completion makes
   this local transition indivisible; it is not cross-thread synchronization.

Sticky EOF still goes through steps1..6 and returns owned empty bytes/eof true
without provider delegation. It therefore cannot generate unbudgeted reads.
For a provider completion, native owned bytes length0..requested_bytes and an
explicit primitive boolean eof are required; snapshot output before exposing
it. Positive short reads with eof false are valid. Zero bytes with eof false,
invalid result kind/buffer/length/flag, thrown/rejected source work or source
failure produce Io, expose no partial bytes and make the handle terminal.
A valid declared denied/interrupted/unsupported source result yields the exact
corresponding fixed tag and also makes the handle terminal. Error outcomes
never expose provider objects. Provider validation is at this trusted adapter
boundary; arbitrary untrusted result getters/callbacks are not supported.

The memory source serves only the retained snapshot slice at that handle's
current cursor; a short-read control can lower the slice length, never change
its contents or resource. An EOF true result requires that the returned slice
ends at the retained snapshot's length. A full final slice may instead report
false and observe EOF on the next request; no-progress without EOF refuses.

On success advance the private cursor by actual byte length only; eof becomes
sticky only on true. Do not infer EOF from a short read. A complete immutable
snapshot cannot change after EOF. Returned byte mutation cannot change the
source or another future result. Budget reservation bounds requested work,
not a promise of universal host CPU/time/memory confinement.

## 6. Close, cancellation and eventual source cleanup

close takes no arguments. Invalid identity yields Denied; wrong arity on a
valid handle yields InvalidRequest without changing state. First valid close
sets closing synchronously, signals cancellation of the pending operation and
prevents any new read/provider delegation. Idempotent valid close returns the
same successful closed outcome. A successful source result committed before
close remains successful; if close happens before commit, discard any result
and resolve that read Interrupted. No cursor advance or byte exposure follows
that cancellation. No budget refund. Read after close returns Closed.

Close itself is prompt and resolves closed after logical invalidation; it does
not wait forever for an uncooperative provider. A pending public read is settled
Interrupted through the registry's own cancellation channel without depending
on provider cooperation. Late provider fulfilments/rejections are consumed and
discarded, never unhandled, never resurrect authority or double-settle. Do not
introduce timers, clocks, environment flags or a hidden scheduler in core.

Logical closure cannot force arbitrary native work to stop, free borrowed host
resources or bound a malicious provider's execution. The memory simulator's
controlled pending work can be released/cancelled deterministically. Any native
adapter must separately prove real cancellation, eventual exact cleanup and
byte stability before its origin is accepted. No native origin is admitted now.
An aborted/terminal read leaves the handle closed to subsequent reads; close
remains successful/idempotent and owns cleanup exactly once.

## 7. Explicit bounded memory/fault controls

The simulator is selected only at the trusted test composition root; the library
cannot import it or switch it on. Use bounded inert fault DATA, not evaluated
code, environment flags or monkeypatches. Its future exact schema/loader must
be committed before implementation; until then a general fault-plan format is
unsupported. No authored assertion/receipt can authorize a runtime origin.

Required direct controls include partial reads, empty/EOF, error/no-progress,
input/output mutation, independent cursors, all per-read/attempt/byte ceilings,
root allocation replay, maximum handle count, rejected widening, copied/forged/
proxy/foreign handles, wrong binding, overlapping Busy, close-before-commit,
commit-before-close, close idempotence and late success/rejection discard.
Use explicit deferred test composition for ordering; no sleep/timer assumptions
or global imported-function/host/state replacements. Exercise raw malformed
inputs and unchanged real limits rather than reducing constants to hit guards.

Negative controls must actually invoke refusals and prove no forbidden provider
call happened. Their assertions prove finite behavior on the tested engine,
not complete static effects, hostile JavaScript-realm isolation, kernel sandbox
confinement or an immutable native filesystem snapshot.

## 8. Implementation sequence and remaining blockers

First review this contract. Then commit each missing exact API/fault/closure
format before its code: pure binding admission and ports; private issuer/read
engine; explicit memory simulator; generated fixed guard and positive/negative
compiled closure proof; separate bounded codec consumer. Reuse existing CAS02/
KILN08 source/artifact infrastructure instead of another executor/store/receipt.
Keep #22032 and #22033 open until their actual implementation checks land.

The registry assumes trusted module loading and uncompromised realm intrinsics
before capture; it is not isolation from arbitrary hostile code in the same
realm. Independently analyze source/dependency/adapter effects and observed
runtime behavior. Full source/artifact/tool/evidence/policy origin binding,
complete effects, live confinement, native/browser qualification, declaration/
static/observed agreement, Warrant context and F13 remain separate blockers.
No registry publication, key/account/enrollment or hardware approval occurs.
