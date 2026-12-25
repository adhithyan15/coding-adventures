# VER35eu — Bounded original-byte context roles remain unauthenticated DATA

Implementation child #22108 of #22019/#21161. Base
b3317e71110d897b780d5bb0c677ede4fef01bb4. Reviewed warehouse designs VER35ei
72ac86edbf571a47e006c0f9d709d080cb0a4979 and VER35et
e615e4527479a357fd3690c05ee6a220dba3c32d are external design references, not
main SDK or consumer availability. Commit this contract before tests/code.

## 1. Scope and fixed API

Add pure `code/scripts/ver35_context_roles.py` with:

```
admit_context_roles(manifest, payloads, *, expected_manifest, algorithm)
```

`manifest` is exact immutable native bytes. `payloads` is an exact native tuple
of sixteen exact immutable bytes objects in the role order below. No paths,
providers, readers, callbacks, mutable views, duck-typed parent reports or
optional roles. The application reads/verifies any retained objects through
existing KILN08/CAS02 ports before calling this function. Do not add a store,
executor, serializer framework, dynamic SDK producer or consumer verifier.

Use existing CAS02 core `Digest` and `HashAlgorithm` types. `expected_manifest`
is an independently supplied exact `Digest`, algorithm `sha256`, 32-byte value.
`algorithm` is an explicitly supplied exact `HashAlgorithm`, name `sha256` and
digest size32; its owned callable is required deterministic/pure. No default
hash/backend and no host acquisition. A caller/provider cannot establish trust
by implementing a type. Composition/import paths belong to the application;
this core does not edit sys.path or acquire a filesystem backend.

The returned frozen `ContextRoles` holds original manifest bytes, its expected
Digest and a tuple of frozen `ContextRole(role,payload,address)` rows. Preserve
role positions even if two roles happen to contain equal bytes. No role is an
alias or inherited qualification. Fresh diagnostic `describe()` dictionaries
may be mutated without changing the admitted object. Dataclasses are immutable
DATA records, not unforgeable certificates or capability handles.

## 2. One deliberately small inert diagnostic profile

Exactly these sixteen roles, each once, in this order:

1. `source-archive`
2. `source-members`
3. `capability-declaration`
4. `generated-interfaces`
5. `sdk-archive`
6. `sdk-distribution`
7. `sdk-launcher`
8. `production-context`
9. `production-product`
10. `instrumented-context`
11. `instrumented-product`
12. `profile`
13. `analysis`
14. `policy`
15. `observation`
16. `proof`

These are opaque original diagnostic role preimages, not reconstructed hash
strings or parsed verdicts. They are not an implemented SDK/support inventory,
archive/member correspondence, generated interface or context schema. An actual
compiler distribution that does not fit this profile must refuse; never split
or truncate it to claim complete SDK evidence. No native installation budget is
chosen or raised here.

Each role length is 1..65536 bytes; aggregate <=524288 bytes. Fixed cardinality
caps row work; per-role64KiB and aggregate512KiB make actual boundary tests small
and reuse the existing bounded source-data scale without representing a real
Rust distribution. The aggregate deliberately limits simultaneous maxima; it
is independently enforced rather than sixteen times the individual cap.
Manifest1..16384 bytes; strict JSON via existing `ver35_json.decode_json`,
container depth4 and structural node budget512, before tree parsing. Budgets
are fixed receiver policy, not caller options. No limit monkeypatching in tests.

## 3. Exact manifest and byte identity

The root has exactly eight fields:

```
{
  "schema": "ver35-context-roles-v1",
  "profile": "bounded-inert-context-data-v1",
  "scope": "byte-role-correspondence-only",
  "origin": "not-authenticated",
  "capability_verdict": "not-evaluated",
  "eligibility": "not-evaluated",
  "members": [ ... sixteen rows ... ],
  "total_length": <positive native integer <=524288>
}
```

Each member has exactly `role`, `length`, `algorithm`, `digest`; role is its
exact fixed label, length a positive native integer within65536, algorithm is
exact string `sha256`, digest exact64 lowercase ASCII hex. Reject booleans as
lengths, unknown/extra/missing fields, profiles, roles, repetitions or reordering.
Require declared lengths equal actual immutable payload lengths and the exact
sum equal total_length before any injected hash call. Admit the complete JSON,
canonical form, external/provider types and full sixteen-row byte/size ledger
before hashing anything. No malformed last role may trigger earlier hash work.

Canonical manifest is `json.dumps(value,sort_keys=True,separators=(",",":"),
ensure_ascii=True,allow_nan=False).encode("ascii") + b"\n"`; demand exact original
byte equality. Reuse strict duplicate/escaped-duplicate/UTF-8/number rejection;
canonical equality also refuses whitespace variants, BOM, escape variants,
noncanonical integers and strings. Original manifest SHA256 must equal the
independent expected Digest, using the supplied CAS02 algorithm. Hash each
original payload and match its manifest Digest. Full original preimages remain
available in the returned rows. A self-consistent changed manifest/expected pin
can still describe different DATA: matching does not authenticate its origin.
No new crypto, signature, receipt/action-key encoding or generic wire writer.

## 4. Refusal, ownership and absent claims

Any ordinary validation/hash-provider failure becomes `ContextRoleError` with
fixed text `context role DATA refused`. Raise the replacement outside caught
handlers so it does not retain caught provider exceptions as cause/context.
Do not expose private paths, raw source, role content or provider messages.
Do not catch BaseException cancellation/interrupts. No claim of Python traceback
isolation or immunity to an arbitrary same-process caller mutating internals.

`describe()` always reports schema/profile/scope above; status `data-only`,
origin `not-authenticated`, capability_verdict/eligibility `not-evaluated`.
Report manifest and sixteen role identity/length summaries and total_length.
Explicitly mark archive_member_binding, managed_installation, source_closure,
invocation_correspondence, complete_effects, consumer_enforcement and
first_instruction_observation as `not-established`. Actual role bytes are
opaque: changed context can be caught against an independent expected byte pin,
not interpreted as semantic equivalence or evidence freshness. Production and
instrumented roles never join numeric compiler IDs or authorize substitution.

No qualified SDK/consumer-context set, positive required gate, authenticated
receipt, capability grant, proof/Warrant/effect/origin/F8/F13/release eligibility.
All VER00 universal consumer-feature/cfg/trait/callback/dependency/source and
native enforcement obligations remain. No §9.4/9.5 deferred-flow implementation.

## 5. Implementation and acceptance

Spec commit -> actual expected-red tests -> implementation -> changelog/README.
Use literal independent role/schema vectors, recording pure hash providers and
existing CAS02 MemoryBackend/VerifiedCAS for an explicit byte-read composition.
No actual host file, source SDK, native/Rust/LLVM/container/private artifact,
installer, signing/key/account/enrollment/registry actions. No global/imported/
host/limit replacements. Keep all existing production modules unchanged.

Test exact/max and one-over per-role/aggregate/manifest budgets, canonical form,
strict malformed JSON/duplicate/UTF-8/depth/breadth/numeric cases; complete native
type/cardinality/role coverage and last-row refusal with zero provider calls;
full length/hash/expected mismatches, role swaps, separate production versus
instrumented data, equal bytes in distinct roles; actual explicit CAS reads;
fresh/frozen output and fixed hash-failure privacy with original causes absent.
Meaningful focused coverage well above95%, current pure VER35 regressions,
registry structure/new command, scoped policy/Ruff/docs/whitespace and mandatory
independent exact-head review. Retain verified warehouse bundle pending a main
slot and proper prerequisite delivery. Parent issues stay open.

## Fresh-main delivery scope

This delivery retains the complete original normative contract above and all
original runtime/test/doc/registry/lesson bytes. Its four original JSON/CAS02
prerequisite blobs and modes remain exact at the fresh delivery baseline. The
external VER35ei/VER35et design references remain separately reviewed warehouse
references, not a main SDK producer or consumer verifier. No native/SDK/context
qualification or capability/eligibility/origin verdict follows from DATA byte
agreement. All original unknowns and fixed inert-profile bounds remain in force.

This addendum changes documentation only; meaningful original focused tests,
scoped policy, source preservation, docs/whitespace and fresh exact-head review
precede any main push. No candidate/native/private artifact/key/registry action.

## Current-main warehouse preparation

This local preparation normal-merges fetched main ef785f4e2cbfccc7363b23d031c4a4d927e4dfe4
into reviewed shelf 3f448e3a9f4651ebe578a1789369019942a3d87b; the complete shelf contract and
previous integration appendix remain the prefix of this file. All eight
non-spec own inputs/modes, four canonical JSON/CAS02 prerequisites and every
other current-main path remain exact. Managed-SDK design #22116 is still a
reviewed open PR, not an available SDK or a qualified native provider. The
consumer-context design #21286 also remains warehouse-only. This change admits
bounded inert original role DATA, not real SDK-sized inventories, semantic
analysis, authenticated issuer origin or execution permission. Repeat the
twelve pure focused controls and scoped policy/docs checks; earlier meaningful
100% scoped coverage applies by exact runtime/test/prerequisite identity.
Wait for actual dependency delivery and a main slot, then refresh, integrate
and obtain independent exact-head review before push. No native/source SDK,
container/candidate, private actual artifacts, keys/accounts or publishing.

## Actual managed-SDK design dependency delivery

The earlier warehouse section records its preparation-time state. SDK design
PR #22116 subsequently merged exact reviewed head
524450519cd89a58733025ed7d7fe70561c2969f as main commit
033dfe31d22600a878b57523696473eabf2020af. Two fresh GitHub observations
confirmed that head and both successful native named gates. This branch now
normal-merges that actual main commit, preserving both incoming Markdown
mode/blobs and the original managed-SDK normative prefix. The design is on
main; no dynamic Rust SDK producer, adoption or native profile is enabled.
All eight original non-spec role inputs and modes, full prior normative/data
contract prefixes, four JSON/CAS02 prerequisites and every other main path
remain exact. This receiver still handles only bounded inert original role
DATA with unauthenticated origin and unevaluated capability/eligibility.
Consumer-context design #21286 remains warehouse-only and establishes no
qualified context. Validate the actual delivery head and independent review
before push; no candidate/native SDK/tool, keys or registry action occurs.
