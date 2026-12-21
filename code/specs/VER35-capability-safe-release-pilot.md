# VER35 — Capability-safe release pilot

**Status:** Owner-directed implementation contract; the gates below are not yet
implemented as one qualified release path. **Pilot:** `rust/wasm-leb128`.
**Coordinator:** [#21158](https://github.com/adhithyan15/coding-adventures/issues/21158).

**Builds on:** [VER00 §8](VER00-verified-shipping-program.md),
[VER08a](VER08a-rust-capability-analyzer.md),
[VER08b](VER08b-runtime-capability-conformance.md),
[VER23a](VER23a-rust-effect-modules.md), [VER31](VER31-tiered-release-standard.md)
and [LEB01](LEB01-wasm-leb128.md). Mutable priorities and execution status live
in GitHub Issues, not in this document.

## 1. Release contract

The owner requires generated narrow capability interfaces, static rejection of
ambient host access, installed sandbox enforcement, independent observation,
negative controls, behavioral evidence, artifact binding and hardware approval
before a package is published through this pilot. Each layer can fail; their
combination supplies reviewable evidence rather than an invulnerability claim.

The VER31 claim/release tier is still computed. A `tested` tier does not waive
this additional eligibility contract. A missing, failing, unresolved, not-run
or not-live **required** check leaves the candidate ineligible. This document
does not change publishing credentials, enable a registry job, approve an
exemption, or assert that the current pilot satisfies the contract.

The first bounded integration targets Linux x86_64/aarch64 where VER08b has live
mechanisms. A Linux observation is not a Windows/macOS enforcement result.
Other targets retain explicit coverage gaps and cannot acquire a qualified
claim by copying the Linux verdict. Ordinary development smoke tests may
remain portable and honest about unavailable rings; they are not the mandatory
release validation.

## 2. Requirements, interfaces and grants

`required_capabilities.json` declares requirements; it does not mint authority.
Generation must be deterministic, use the existing schema/taxonomy and emit
only admitted narrow operations. Unsupported generation must be explicit.
Generated library code must not construct or default to a native provider.

The application binds scoped implementations. A reader of one input receives
only a read handle to that resource, not a directory, arbitrary `open(path)`,
write/delete operations or a host SDK object. Scope is enforced at use time by
the trusted provider/broker, with attenuation and sealing as VER00 §8.6.4
requires. Structural interfaces and constructible witness tokens are not
confinement. Core contracts describe bytes, partial reads, EOF, errors and
lifetime without requiring native paths or descriptors.

The codec remains pure (`capabilities: []`). A separate demo/integration
consumer will request a generated read-only file-like interface, call the
codec with supplied bytes, and demonstrate native, memory/recording/denying,
fault-injecting and separately qualified browser implementations. Do not give
the codec filesystem authority merely to demonstrate generation. Do not
introduce a published runtime dependency contrary to VER31 F8.

## 3. Analysis, observation and enforcement

Static validation checks both effects against declarations and the rule that
reusable code reaches host services exclusively through approved interfaces.
Declaring a capability does not excuse a direct host-API call. Cover the actual
shipped targets, generated code, initialization, dependency/adapter boundaries
and build configuration; unknown closure members cannot be assumed pure.
Build/install tools need separately constrained authority during execution.

Let D be declared package-level effects, S statically inferred effects, and O
observed package operations, including denied attempts. Over the qualified
closure and documented runtime baseline, require:

- S is contained in D; otherwise fail for under-declaration.
- O is contained in D; otherwise fail for an undeclared attempt.
- O is contained in S; otherwise fail and add analyzer regression coverage.

The intended soundness argument is that every possible admitted effect is
contained in S. Recomputing the same lexical analysis does not independently
prove that argument. VER08a's known false negatives, dependency/macro limits and
resource-target limits remain explicit until actually closed or excluded by a
checked subset. A source certificate's `proved` string is not a blanket
whole-artifact or analyzer-soundness claim.

The sandbox plan, observer, baseline and mapping come from reviewed trusted
policy, not the candidate's proposed implementation. Runtime baseline operations
must be versioned and justified; allocator support is not general filesystem
authority. Initialization, inherited descriptors/environment and preloaded
state require explicit coverage. A required observer that yields no usable
trace fails; silence is not evidence of purity.

## 4. Mandatory runtime profile

The existing VER08b package harness uses `Rings::ALL`: main in-process
seccomp/Landlock enforcement, independent strace observation, negative controls
and Docker isolation. The pilot's mandatory Linux validation must select all
rings and require both the main gate/observer and container to be live.

For the existing harness, `RCG_STRICT=1` makes unavailable main/observer support
fail; `RCG_REQUIRE_DOCKER=1` makes an unavailable selected container ring fail.
Use both in the pilot's mandatory Linux BUILD. A strict main run alone, with
Docker optional, does not satisfy this section. Keep optional development
invocations distinguishable from mandatory validation. Inspect nested evidence
and actual command exit status; a top-level pass must not hide a required
container's `not-live` result.

Any newly needed runtime/checker behavior requires its own bounded contract and
checks before implementation. Do not broaden the runtime baseline, grants or
exceptions merely to obtain a green run. A broad resource category is not
proof of an exact resource restriction.

Negative controls use harmless synthetic resources and separately identified
runs, never real wallets or user secrets. Establish the positive premise and
specific expected refusal; any nonzero exit is not enough. Controls must show
each selected enforcement/observation mechanism catches its intended violation.
A test-mode bypass must not enter the published codec artifact.

Observation establishes exercised-path behavior. It does not defeat dormant or
environment-sensitive behavior on its own. For a production confinement claim,
the supported consumer must install its boundary too; an unrestricted native
library normally shares process authority. Environment/mapped-memory effects
and other non-syscall behavior remain separate analysis/host obligations.

## 5. Candidate evidence and eligibility

Bind immutable source/export representation, exact artifact length/digest,
package/version/destination, capability declaration, shipped closure,
certificate/checker identity, runtime policy/baseline/evidence, security review
and Warrant evidence. Reuse existing verifiers/schemas where they apply; define
any new handoff precisely before implementation. A builder-authored success
boolean is not independently established evidence.

A queue may display blocked candidates but must not offer them as ready for
approval. Show behavior and capability assurance separately, including actual
coverage, assumptions, new effective grants and unknowns. Compare capability
changes with the previous immutable release baseline; a first release has no
previous grants. Changing declaration, artifact or relevant policy invalidates
the associated approval. Editing installed JSON grants nothing.

Artifact verification must cover the bytes uploaded, not only discover a
mismatch after publication. Cargo publication repackages from source: qualify
that boundary before claiming it transmits a previously approved archive.
Native registry-signature transformations require narrowly specified payload
verification, not an unbounded exception to digest matching.

## 6. Owner approval and publication

After evidence is complete, the local client signs a canonical versioned record
of exact package/artifact/declaration/closure/evidence/policy/destination
identities using an enrolled hardware key. Preserve user presence and user
verification checks, key rotation/revocation, and independent trust bootstrap.
The approval is not a source-proof waiver. Client OS and batch-vs-per-package
interaction remain separate owner preferences; a mobile client can use a
qualified signature backend under the same semantic record later.

Approval PRs contain data only. Source revision R and approval merge commit M
are distinct; do not rebuild R's approved artifacts from whatever M happens to
contain. Trusted checks reject changed inputs and forbidden paths before any
publisher identity is available. GitHub review/auto-merge rules remain in force;
a signature is not automatically a GitHub review.

Per-registry publishers recheck current approval/policy and exact artifact
identity before obtaining narrow credentials. They do not run candidate builds
or package-supplied configuration/hooks with publication authority. Cross-registry
batches are not atomic; keep per-package receipts and permit retries only for
the same approved identity under the defined publication authorization rules.
The existing VER31 signed-tag/protected-environment requirements remain until
explicitly amended. No actual registry publication is authorized by this spec.

## 7. Implementation boundaries

The first integration reuses the six codec exports, existing generated Warrant
evidence and VER08b runtime harness. Known source proof, analyzer and artifact
coverage gaps are blockers to the claims they qualify, not a task to invent
new success labels. In particular, selecting this pilot does not discharge
VER08a's open findings or make the report's E2/E5 live.

[#21159](https://github.com/adhithyan15/coding-adventures/issues/21159) records this
contract. [#21160](https://github.com/adhithyan15/coding-adventures/issues/21160)
qualifies mandatory runtime rings; [#21161](https://github.com/adhithyan15/coding-adventures/issues/21161)
tracks evidence binding; [#21162](https://github.com/adhithyan15/coding-adventures/issues/21162)
tracks the scoped consumer; [#21163](https://github.com/adhithyan15/coding-adventures/issues/21163)
tracks hardware artifact approval. These are references, not a duplicate status
ledger. Coordinate shared generation with existing #21007, sandbox work with
#132, and stale report regeneration with #21061.


## Consumer context design follow-up

[VER35et](VER35et-consumer-context-before-execution.md) records #21286's
pre-build/pre-install/pre-import consumer boundary. It preserves VER00's
coverage of every consumer-enableable cfg/feature/extra and the separate
source/trait/dependency/effect/origin obligations. A source archive signature,
matching context DTO or finite runtime observation cannot silently qualify a
different consumer rebuild or an unrestricted native process.

This is a design reference only: the qualified consumer-context set established
by this work is empty; no verifier, installer, SDK/provider, policy or activation
is implemented. Existing F13 and VER00 section12.1 deferred-flow restrictions
remain unchanged. Source/evidence production and exact context/enforcement
qualification precede owner hardware approval and any publication operation.
