# VER35et — Consumer context admission precedes candidate execution

Design slice of #21286 under #21158/#21256/#21184/#21161, complementary to
#21163 and managed SDK work #21369/#22019. Base
b3317e71110d897b780d5bb0c677ede4fef01bb4. Commit before follow-on docs or any
future implementation. Current PR22104/22107 failures/conflicts/actual merges
and the two-PR limit interrupt this local work. This is Markdown DESIGN only;
no consumer verifier, installer, trust root, provider or activation exists here.
**The qualified consumer-context set established by this work is EMPTY.**

## 1. Preserve the stronger program obligations

[VER00 §8.6.2](VER00-verified-shipping-program.md) requires analysis of compiled/
expanded code and EVERY consumer-enableable feature, extra and cfg, including
build-time code and implicit/native/dependency boundaries. This design does
not narrow that requirement to the configuration observed by one harness,
allow a candidate to exclude inconvenient branches, introduce a downgrade or
approve an exemption. Unsupported or unresolved scope cannot inherit a pure
verdict, a language-confinement label or a passing required gate.

Source archive identity/signature binds bytes under an actual trust policy;
it does not establish how another compiler/environment expands, links or runs
them. Observed behavior is specific to the exercised paths and context. A
matching report, producer success flag, six-function export inventory or
matching JSON/LCOV/native metadata count does not establish complete effects,
all traits/callbacks/configurations or an independent code universe. Preserve
#21184/#21256/#21161/#21303 and the pilot's existing unknowns and strict refusals.

Qualification contexts are an additional binding obligation, not permission to
weaken universal shipped-scope analysis. Any future restriction on what a
consumer can enable must be part of the actually shipped/enforced contract,
independently justified against VER00 and reviewed before implementation. A
support-list document or a caller-authored context record enforces nothing.
No supported set or context selector is introduced by this design.

## 2. The gate must run before the first candidate instruction

The boundary belongs to independently trusted consumer orchestration. It must
admit the source/artifact/context and install the required confinement BEFORE
candidate-controlled build, install, import, loader or runtime work. Checking
a package from its own build.rs, postinstall, __init__, initializer, first API
call or self-check occurs too late to establish that boundary. An unverified
artifact must not be loaded merely to query its metadata or version.

| Distribution form | What must precede candidate code |
| --- | --- |
| Source registry / downstream rebuild | Admit original archive/member/declaration closure, the actual managed build context and build-time dependencies/hooks/macros/plugins; dispatch only inside the approved boundary, then bind the actual resulting product before execution |
| Prebuilt native artifact | Admit exact shipped members and actual loader/runtime/dependency/configuration context before mapping/loading any candidate member; no self-verification after startup |
| Browser / WebAssembly / JavaScript | Trusted loader validates exact bytes, closed imports/exports and actual engine/host bindings before import, evaluation or instantiation; no artifact-selected verifier or external resolution |
| Python/Ruby/npm and similar source/install hooks | Treat build backends, lifecycle hooks, entry modules and their dependency/tool startup as candidate execution; ordinary installation is not a trusted verifier |

These are required relationships, not implemented platform support. Metadata
queries can themselves invoke tools, resolve configuration, access external
resources or start loaders; they require the managed/scoped tool boundary too.
No source-selected compiler wrapper, plugin, interpreter, parser, verifier,
backend, environment fallback or trust root may be consulted as authority.

An unrestricted native library normally shares its process's authority. A
library self-check, signed declaration or generated interface does not install
an OS boundary. An unsupported installer/launcher or arbitrary direct OS
invocation is outside a verified consumer path; do not claim global prevention
of execution without an actual enforcing mechanism. Independently test the
real supported entry path and refusal before candidate entry. Missing/skipped
platform controls leave the claim unavailable.

## 3. Bind roles without inventing an approval or SDK protocol

Reuse existing VER35 source/artifact/evidence roles, KILN08 retained byte ports,
CAS02 actual read/identity/readback semantics and Kiln-owned SDK/tool/native
contracts. The reviewed warehouse design VER35ei at
72ac86edbf571a47e006c0f9d709d080cb0a4979, path
code/specs/VER35ei-managed-rust-sdk-adoption-boundary.md, remains a separately
tracked #22019 proposal, not current-main adoption. KILN11's static fixture
profile does not admit a dynamic Rust/Git/Python SDK or a consumer rebuild.
KILN17/18 remain draft roadmaps. Add no parallel store, executor, receipt/key
encoding, source-selected trust policy or cryptographic mechanism here.

A future complete binding must distinguish at least:

- Original source/archive and member bytes, package/version/destination,
  capability declaration/catalog and generated interfaces, admitted exports,
  modules and all shipped/build-time/dependency members.
- Exact managed compiler/interpreter/tool distribution, launcher, sysroot,
  linker, target/architecture/CPU features, macro/plugin and native/runtime/
  loader support closure. Executable hashes/version strings are not managed
  installation provenance or complete dynamic support inventories.
- Actual compiler/linker flags, cfg/features/extras, resolved dependency and
  lock/configuration inputs, effective environment/search paths, build system,
  working/resource roots and scoped grants. Ambient state or omitted implicit
  dependencies cannot be normalized into an approved default.
- Production versus instrumented products and their own invocation-local
  source/ID namespaces; actual output bytes, complete interfaces/loaded graph,
  analyzer/checker/policy/baseline, independent observation and proof context.
- Evidence origin/freshness/custody and authorization under an independently
  established trust root, with revocation/update policy and concrete consumer
  enforcement. Source approval is distinct from consumer action authority.

Full required preimages and actual owned handoffs are necessary for claimed
correspondence. Matching caller-authored digests, boolean seals or type-shaped
DTOs are not observations/authentication. Immutable bytes, data consistency,
authenticated origin, capability grants and release eligibility remain separate.
A digest binds exact bytes only relative to an independently trusted expected
identity; it is not a code-honesty or installer-confinement assertion.

## 4. Refuse drift, unknowns and partial premises before dispatch

A future verifier must use pinned trusted policy/checker code outside the
candidate's execution/credential domain. Admit complete bounded input before
provider work or any build/install/import dispatch. The candidate cannot choose
its expected root/context/SDK/profile, optional evidence, verifier or exception.
No fallback, retry under a looser context, automatic declaration widening,
unknown-to-pass conversion or merely warning before executing is permitted.

Same source/package/version with changed compiler, target, feature combination,
flags, generated/dependency member, runtime, policy, grant or environment is a
new/unqualified context until its required evidence and enforcement are actually
established. Reuse only explicitly proved context equivalence; string matching,
common producer counts and a deterministic rebuild do not establish it. As
VER00 §12.1 records, a deterministic malicious hook can inject the same bytes
into both builds. Reproducibility cannot repair missing source/effect proof.

Keep source/build/installation code away from publisher/signing credentials
and from the trusted judgments about it. Downstream builders also need their
actual scoped build-time boundary; a later product-byte comparison cannot undo
hook/macro/loader effects that already occurred. Observation/confinement must
cover the claimed entry boundary, including first-instruction startup where
required; an armed suffix leaves a distinct unresolved prefix obligation.

Generated interfaces and sealed resource handles retain VER00 §8.6.4's
consumer-bound attenuation: declaring a logical label or editing installed JSON
grants no authority. Static analysis must independently reject direct host
escapes or unresolved constructs at the declared standard. Actual scoped
runtime enforcement/observation must catch denied attempts even if code handles
the error. Finite successes and denials do not prove dormant behavior absent;
all source, traits, callbacks, generated/conditional/native/dependency scope
remains independently required. Memory-origin controls do not qualify native
or browser backends.

## 5. Approval, user interfaces and mobile remain separate

Hardware approval eventually binds the exact immutable artifact/declaration/
closure/evidence/policy/destination and supported context contract from #21163;
it cannot waive missing consumer/effect/origin evidence or sign universal source
honesty into existence. Preserve source revision versus approval merge identity
and opaque-byte publication. A future mobile signer can implement the same
semantic approval contract under its own actually qualified trust/enrollment
backend; it does not receive a native source factory or automatically protect
installed consumers.

A queue may show blocked candidates and precise missing evidence. It must not
show an unsupported context as ready to approve/install/execute. The verifier,
loader, policy/updater and approval client and their actual distribution/
installation path belong to the trust base; package metadata cannot update
that root. Ordinary GitHub review/CI is not a hardware signature, and signing
alone does not enforce a consumer entry path.

VER00 §12.1 explicitly defers implementation of §9.4/§9.5 until their recorded
findings are resolved. This design changes none of those restrictions, resolves
no enrollment/account/client-root issue and implements no publishing/signing
flow. No registry, key, biometric, device/account or enrollment action occurs.

## 6. Reviewable implementation sequence and future controls

1. Specify the separate bounded context-role DATA contract before code under
   #22019/#21161, using existing byte/digest/CAS roles. Its output stays partial
   DATA with unauthenticated origin and eligibility unevaluated; it is not the
   consumer verifier or a dynamic SDK producer.
2. Coordinate real managed tool/producer/support/native contracts with Kiln's
   owner. Establish all source/trait/cfg/module/import/effect/instance/dependency/
   universe and origin/observation obligations without skips or profile widening.
3. Specify actual consumer trust bootstrap, immutable policy/update path,
   pre-build/pre-import entry and scoped enforcement for each proposed platform.
   Default to unsupported until the concrete path is implemented and qualified.
4. Exercise harmless original-byte/context mismatches: same source with changed
   compiler/target/features/flags/env/dependencies/generated product/policy;
   missing evidence, stale products and malformed/over-budget input. Prove zero
   candidate entry on each refused path. No executable evasion payload or user
   secrets. Model data tests cannot substitute a fabricated verifier success.
5. Run actual positive premises and source/product/checker/enforcement drift/
   negative controls in capable consumer lanes at the same expected head.
   Separate source versus prebuilt/Web context claims and preserve all unknowns.
   Only then review concrete activation; owner approval remains unavailable
   until all earlier obligations and deferred-flow findings are resolved.

For this three-Markdown-only slice, run source-reference/Git preservation,
docs/lessons/whitespace and independent exact-head review. No runtime tests are
needed to validate documentation. No native/source/candidate/SDK/LLVM/container/
private actual artifact inspection/execution, installer/loader/CI/provider/
policy activation, registry/key/enrollment/F13 or package qualification occurs.

## Fresh-main documentation delivery

Retain the complete original normative design above. The delivery preserves
its original pilot append and changelog, with the nine original main reference
blobs unchanged at this baseline. The separate reviewed SDK and context-role
DATA shelves are references, not main SDK/consumer enforcement availability.
The qualified consumer-context set remains EMPTY, universal consumer-enableable
feature/cfg/source/dependency/trait/callback obligations stay mandatory, and
VER00 deferred approval/enrollment flows remain unimplemented. No candidate
entry path, installer/loader, native tool, key/registry or qualification action
is introduced. Validate these three Markdown paths with source preservation,
docs/whitespace and independent exact-head review; no runtime tests are needed.

## Current-main warehouse refresh

This documentation-only refresh normal-merges fetched main
ef785f4e2cbfccc7363b23d031c4a4d927e4dfe4 into reviewed shelf
5560ed4f9b452a410db2321879abe1900a60f55b. The entire prior design is retained as the
prefix of this file, while the original pilot append and changelog remain
byte/mode exact. All nine original main reference inputs remain exact; every
other main path is unchanged. At preparation time, SDK design PR #22116 is
still open and context-role DATA #22108 is a reviewed warehouse shelf. Neither
is an available dynamic SDK, authenticated origin or consumer enforcement.
The qualified consumer-context set remains EMPTY. Universal shipped scope and
the trusted pre-build/pre-install/pre-import/loader gate remain requirements,
not implementations. VER00 deferred approval/enrollment restrictions remain
in force. Validate source-reference preservation, docs/shards/whitespace and
independent exact-head review; no runtime test or candidate/native/SDK/tool,
private-artifact, device, key, registry or account action is involved.


## Actual SDK-design and role-DATA main delivery

This design-only delivery is child #22214 of the still-open #21286. Its normal
integration base includes actual role-DATA main
`699914957bf00f97a5296a2a5f706653e3f5297d`. SDK boundary DESIGN PR22116 merged
reviewed head `524450519cd89a58733025ed7d7fe70561c2969f` as main
`033dfe31d22600a878b57523696473eabf2020af`; role-DATA PR22199 merged reviewed
head `381c061a1f8f1e5f945f92960e3e1c6857ede3e2` as that current base. Both actual
merges have independently checked expected-head GitHub gates and custody.

Earlier pending/warehouse status paragraphs are historical preparation records.
The SDK contract and bounded role-DATA implementation are now on main. The
former remains a design, with no dynamic SDK producer/adoption; the latter
establishes bounded byte/data consistency, not authenticated origin, a capability
grant, release eligibility, consumer-context admission or confinement. Neither
starts a candidate, installs a consumer verifier or supplies an actual managed
compiler/loader/installation boundary.

The complete reviewed consumer design remains the prefix of this file. Its
original pilot append and changelog stay exact. All nine original VER00/KILN/
CAS inputs remain unchanged; the actual merged SDK document retains its full
original normative prefix plus its reviewed delivery appendix. Keep every other
current-main path unchanged. Current D21i PR22213 checks/conflicts/actual merge
retain priority, with at most two main PRs.

Closing this documentation child does not close #21286. Actual context-mismatch
controls, trust bootstrap/update policy, enforced pre-build/pre-install/pre-import/
loader entry and supported consumer lanes still need implementation and evidence.
The qualified consumer-context set remains EMPTY. Universal shipped-scope
analysis and all source/trait/callback/cfg/module/import/native/dependency/universe/
origin obligations, VER00 deferred approval/enrollment restrictions and F8/F13
blockers remain unchanged. Validate these three Markdown paths by source/Git
preservation, docs/shards/whitespace and independent exact-head design review;
no runtime test, provider/installer/loader activation or publication occurs.
