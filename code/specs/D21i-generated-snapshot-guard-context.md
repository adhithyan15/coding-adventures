# D21i — A fixed generated context without library mint imports

Work item #22042 under #22032/#22033. Stack on reviewed D21h memory engine.
**Proposed design only.** This changes no registry API, generator output, schema,
catalog, runtime grant/profile, enforcement or adopted authority. Commit before
any context/guard implementation; exact APIs/formats and controls need their
own committed contract. No package qualification or F13.

## 1. Resolve the expected-binding/import cycle explicitly

D21h verifies a handle against a sealed binding chosen by trusted composition.
A generated library guard must not take an arbitrary verifier or let its caller
choose the expected binding. D21f §4 describes a fixed read-only assembly context.
If that context directly imports an issuer-construction program module, the
library's transitive module graph may include privileged host construction.
Narrow exports alone do not discharge the existing independent closure rules.
There is no active guard in D21h, so this is an implementation prerequisite,
not an assertion that a deployed guard already granted excess authority.

Refine the future D21f context through a pure generated per-instance identity
and exactly-once issuer-authorized registration inside the same existing
registry owner. The generated context/guard never imports program construction,
/host, private registry modules, adapters or testing code. Keep the existing
sealed binding and resource records; add no parallel issuer/store/service,
string lookup, process-global sentinel or caller-verifier option.

The role boundaries are deliberately different:

| Role | May do | Cannot infer |
| --- | --- | --- |
| Generated context factory | Allocate a frozen opaque context and a guard closing over it | Creating an object is not a grant or registration. |
| Trusted program | Admit original requirement/catalog/binding, select authorized resource, issue then register one pair | Label/canonical DATA does not authenticate source or policy origin. |
| Registry owner | Check its private issuer/pair records and store one identity association | A caller's structural record or origin string is not authority. |
| Generated library guard | Verify a handle through its own fixed context and compare embedded requirement metadata | Read-only verification cannot mint/widen or certify complete effects. |
| Independent release checks | Inspect actual source/import/compiled/effect/origin closure | A finite graph/behavior test alone is not universal honesty. |

## 2. Pure generated per-instance context

The proposed generated factory takes no arguments. It creates a new empty
frozen null-prototype context object and a guard function that privately closes
over that exact object and its fixed generated requirement. The returned
read-only pair exposes the context for program registration and the guard for
the owning library instance. It exposes no setter, source, issuer, provider,
parent grant or way to replace the captured expected context.

The library creates and retains this pair internally when constructing its
instance. Its public construction/use API accepts no guard/verifier callback,
caller-selected expected binding or backend. It may expose its read-only context
identity to trusted program composition; the program never supplies the guard
function the library will call. A versioned implementation contract must fix
these emitted paths/exports and the actual consumer API before code.

Constructible context objects are intentionally not sealed authority. An
unregistered context verifies nothing. An independently created/cloned/proxy
context is another identity and cannot stand in for the captured object. An
attacker who can construct another guard/context pair has still obtained no
registered source. The program must register only its intended actual library
instance, not discover one by a name/hash or accept an authored passing receipt.
Identity equivalence and the actual library/guard module instance require the
later compiled source/closure proof, not just source-text equality.

For this single-resource profile, prefer an unknown handle argument over an
untrusted capability bag whose property reads could call getters. The generated
guard can construct its own frozen exact resource bag after registry verification.
The exact output/error/arity protocol remains the generator-format prerequisite;
this design does not silently change D21d's standalone types-only format.

## 3. Privileged exactly-once registration

A proposed privileged host operation receives the actual sealed issuer,
opaque context object, issued handle and sealed binding. It must establish from
private records that the issuer owns that exact pair and resource, the pair is
live, unused and unregistered, and the context is unregistered in this registry.
No user fields, getters, labels or structural claimed grants prove ownership.
Treat the context only as an opaque non-null object key; WeakMap identity lookup
needs no proxy/property inspection. The generated normal context is frozen, but
its shape/frozenness is not the source of authorization.

Unused means no accepted read reservation, pending read, EOF, terminal error,
logical close or cleanup. Check private remaining counters against the original
child allocation, cursor/state and pending flags; invalid pre-debit requests
need not consume a fresh pair. Registration is not transfer of a previously
consumed cursor. Require exactly one context per issued pair and one pair per
context. This profile does not silently share a mutable reader among consumers.

Perform every check before changing either association. Registration itself
issues no handle, performs no source read/cleanup, changes no grant/budget and
refunds nothing. Commit the association atomically with no caller callbacks
between checks and writes, under the supported intact-realm execution model.
Known foreign/forged/closed/used/duplicate contexts or pairs refuse with fixed
errors and leave both sides unchanged. The exact callable names/arity/error
protocol must be committed with the implementation subitem before code.

No existing association is replaced, reused as a default or refreshed after
close/error. A valid preexisting registration of the wrong pair must make the
program's attempted registration fail; it cannot silently accept that record
or continue execution. A program that holds issuer authority remains trusted
and can make an incorrect authorization decision; this protocol is not an
independent policy/origin authenticator. Importing mint from library code is
still a release-blocking source/closure violation, not excused by sim origin.

## 4. Read-only verification and exact requirement correspondence

A proposed root verification operation takes handle plus opaque context and
uses private registration records to select the expected sealed pair. It then
performs existing instance/binding/handle/liveness checks. Unknown, unregistered,
forged, foreign, cloned/proxy or mismatched identities return a fixed refusal
without calling candidate methods or inspecting candidate fields. No name,
resource string or content digest substitutes for private identity.

The generated guard supplies its captured context internally. Its public call
has no expected-context/binding or verifier parameter. It compares the trusted
record with its embedded admitted profile/read action/exact resource label and
binding metadata. For the first versioned generator format, require exact
selected binding-limit correspondence rather than silently accepting a different
allocation; admission of lower catalog limits remains D21g DATA, not policy
approval. Fix that strict comparison and all emitted metadata in the exact
format contract before implementation. Registry registration itself does not
pretend to parse or authenticate original catalog/manifest bytes.

All canonical input strings remain descriptive correspondence, not raw-byte
source authentication. The trusted program must wire original admitted data
and its actual selected resource into issue/registration. Independent actual
source/tool/catalog/policy/compiled artifact/CI freshness/origin binding remains
#22032/#21161. A valid private handle can still be used by malicious code that
escapes to ambient host APIs; complete static effects and live observation stay
independent blockers. No new signature/token system is introduced here.

## 5. Lifetime, multiple instances and duplicate modules

Multiple library instances create distinct pure contexts and require distinct
fresh issued pairs, each reserving its own child budgets from the parent.
Constructing unlimited unregistered contexts gives no filesystem or source
access and consumes no issuer budget; it is ordinary heap allocation, not a
claim of a process-wide memory quota. Actual successful delegated grants remain
bounded by D21h root allocations/lifetime slots. No process-global permission
switch or name registry is introduced.

Closing/terminating a pair makes context verification refuse. The association
remains non-rebindable for that context identity; a new library instance needs
a new context and new allocation. Weak identity records may become garbage
collectable when their actual objects are unreachable, but no root budget or
issuance slot is refunded and the same reachable context cannot be reset.
No cross-realm/worker serialization or independently installed-copy compatibility.

Test three different boundaries: actual same-instance context/issuer/guard
composition succeeds; a second context-module copy remains unregistered even
with the first registry; a second actual registry-module copy cannot recognize
the first handle/binding/registration. Copy entire compiled graphs when proving
duplicate registries; query-string reexports may resolve the same private module.
Do not use a global ID/sentinel or monkeypatch module state to simulate copies.
Registration of one library instance must not enable another's context.

## 6. Source/import/packing proof and F8

The pure generated context module depends only on fixed ordinary VM intrinsics;
it imports no program/host/provider/mint module. The guard imports only its
read-only registry entry, its own context and erased generated contract as
specified by the later format. The trusted program imports the privileged host
entry and the intended actual consumer instance/context. Those are separate
source roles; a library cannot acquire host authority through a generated option.

The private registry implementation necessarily owns both verify and mint.
A public export-map restriction is not proof that hostile source cannot import
internal files, dynamically resolve modules or call ambient APIs. Exact source
role/import/export/dispatch/effect checks must reject unauthorized mint/host/
private/sim/dependency reachability and preserve unknowns; a five-module graph
fixture does not replace that analyzer. Never weaken those rules merely to
make a generated artifact appear green. Their complete adoption remains open.

Preserve empty runtime dependency tables and source/shipped metadata agreement.
Prove one actual private registry/context identity in the closed final assembly,
all exact source/generated/build inputs, no external runtime module resolution
and absence of test/adapter authority in the consumer-visible API. Use existing
CAS02/KILN08 source/artifact infrastructure, no new receipt/store/executor.
Fresh main integration and exact-head checks/review precede any delivery.

## 7. Ordered implementation and acceptance

First review this design and its D21f refinement. Then specify exact registry
registration/read-only API and negative controls before its code. Next commit
the deterministic context/guard generator format, drift and closure rules before
emission code. Only after actual source/compiled/import/effect checks may a
separate bounded codec consumer activate that context/guard. Keep every missing
check blocking; do not mark #22032 or #22033 complete from this design.

Required controls include unregistered/cloned/foreign contexts, wrong issuer/
handle/binding, reused or consumed pair, concurrent/pending read, closed/terminal
lifetime, registration replay/collision/no-state-change, exact lower-limit/
resource/action mismatch, multiple independent instances, getter/proxy identity
handling, actual duplicate context/registry graphs and unchanged v1 budgets/
Busy/cleanup-Io behavior. No global/import/host/limit/environment mutation.

This contract is a proposal, not an adopted permission, passing analyzer,
authenticated execution receipt or release qualification. Native/browser
acquisition, complete effects/declared-static-observed agreement, hostile
runtime confinement, exact evidence/origin/Warrant context and hardware-bound
F13 approval remain separate. No registry/key/account/enrollment operation.


## Fresh-main delivery boundary

This design-only delivery starts from actual memory-registry main
`646773b4a91aa4873310bf5f1478f91882e00c21`, after PR22194 merged reviewed head
`d885c1aadcdfb28894c8483afe08a7d85ad9a01c` with both required native GitHub
gates successful. All nineteen registry package entries and twenty-one generator
prerequisites are mode/blob-exact to the original design base.

The complete normative design prefix is retained from reviewed warehouse
`60925c774edb34695a310de95cabce6871b4a609`. Apply only its intended D21f
context-linkage paragraph refinement to current main; retain every other D21f
line, including the existing fresh-main delivery appendix. Commit both contract
changes before the unchanged original changelog companion.

The merged memory engine remains a simulator with trusted composition. These
Markdown changes implement no registration API, generated guard or consumer
activation. Exact API/generator contracts and source/compiled/import/effect/
origin checks remain prerequisites. Native/browser confinement, F8, Warrant,
hardware-bound F13 and release qualification remain unavailable.

## 8. D21k concrete module split

D21k fixes the conceptual factory as two generated modules: a pure no-import
context allocator, and a guard factory importing that allocator plus only the
fixed read-only registry entry. The latter returns the frozen context/guard
pair and captures its own freshly allocated identity. Neither imports trusted
program construction or host/mint. This makes §§2/6 concrete; it does not
introduce a caller-selected context/verifier or claim the guard module has no
runtime dependency. The fixed registry import requires later exact closed-
assembly bundling and source/import/effect/origin proofs before F8 or consumer
activation. D21j supplies once-only registration; D21k remains design only.
