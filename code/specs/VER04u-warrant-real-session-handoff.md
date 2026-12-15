# VER04u — Warrant v2 real-session handoff

**Status:** Draft for static contract review. It grants no provider, lane, session-adoption, runtime, or release qualification.

**Parent:** VER04r defines the closed warrant-corpus-v2 profile, generator, independent verifier, lane rules, and Go-v2 migration point. VER04i defines the v1 lane architecture. Issue #20957 defines the shared verifier-to-real-session handoff requirement. BVM04d defines Board VM SDK behavior; it is not a session Warrant module.

## 1. Purpose and boundaries

This contract specifies a language-neutral host handoff that joins the existing independent v2 verifier to a real lane execution over the same immutable inputs. It is a host evidence join, not another lane adapter, oracle, generator, supervisor, sandbox, proof kernel, or release gate.

The work is ordered in separate stages: provider bootstrap and qualification; verifier-to-subject handoff; an additive Go-v2 lane; a bounded public CRC adopter; and, later, a separate session Warrant module with generated or corpus-enumerated real-export transcripts. Go v1 remains usable until VER04r S13 and is not rewritten as v2.

The first Go adopter can establish CRC behavior only. CRC vectors do not establish framing, handshake, response validation, ownership, deadlines, concurrency, or idempotent close. Session qualification needs a session Warrant specification, committed session cases, real Go public export bindings, and session-specific independent expected classifications. BVM04d is an SDK contract, not a replacement for those cases.

No stage claims whole-program proof, release readiness, unsupported-IR coverage, general process containment, or elimination of all CWEs. Record every capability and platform gap.

## 2. Terms and identities

Roles are distinct:

- **Verifier:** the existing independent Python warrant-oracle verify-v2 command.
- **Subject:** a real lane command that invokes public exports and emits its own lane manifest.
- **Provider:** the qualified host-owned process facility used for verifier, subject, and controls.
- **External judge:** checks outside the lane adapter that determine whether positive and refusal outcomes match their declared conditions.

The identity set MUST bind raw bytes and SHA-256 for the Warrant specification, profile, corpus/index, TFV cases, chunks, binding, and every consumed generated artifact. It MUST also identify generator and version, verifier source/tool, subject runner/adapter source, public export source, build toolchain, exact argv, relevant environment, and platform assumptions. Repository sources MUST include commit and tree. Dirty/generated sources MUST include changed paths and content digests. Record the actually loaded adapter/backend and declared profile semantics, not only caller intent. Record PID and UID namespace context and any changes across launcher, wrapper, supervisor, verifier, and subject.

Check identities before execution and after every child terminates. Any drift makes the run incomplete. Stage inputs read-only or otherwise keep them stable. Write subject output only to a fresh output location; never rewrite accepted input files in place. Run regeneration/drift checks in scratch space.

## 3. Provider bootstrap and qualification

Provider qualification precedes the handoff and new language adapters. Inspect exact VER35/#21219 source, API, tests, and remaining limitations. Native-validator qualification does not transfer to Go, Node, source runners, or this handoff by implication.

Reuse a compatible reviewed owned-process facility. If it cannot meet this contract, review the smallest extension at its existing boundary; do not create a second generic supervisor. An enum addition, injected capability return, inherited stdio, decoded re-encoding, or caller-supplied PASS is not a qualified provider.

Every provider request MUST give a finite resource plan before launch: absolute executable identity; argument vector without a shell; working directory; bounded environment; wall deadline; stdout/stderr byte limits; output-file limits; child/descendant ownership method; cleanup grace; and terminal wait/reap rule. Missing or unbounded values cause prelaunch refusal. Limits and ownership MUST map to enforced implementation and independent controls.

Preserve exact raw stdout/stderr bytes, byte counts and digests, truncation/read-error flags, launch, wrapper, supervisor, verifier, and subject statuses, timestamps, and resource observations in distinct typed fields. A read error is not EOF. Exit zero is insufficient when capture is partial, a limit was exceeded, or child disposition is unknown. Label resource values as owned or global and sampled or enforced; list guards as tested or deferred. Preserve failed attempts and identify reconstructed artifacts. Capture-core evidence is not public cgroup containment: the current public supervisor requires writable delegated cgroup v2, and the present runner has a read-only cgroup root. A positive public containment result remains pending a delegated environment.

For launched children, retain identity, drain bounded streams, apply reviewed cleanup on failure/deadline, wait for terminal status, and record reap status. Do not signal a process group after losing safe ownership identity. An exception after child creation still enters cleanup. Unknown terminal disposition blocks acceptance.

Independent provider controls MUST cover ordinary completion, nonzero exit, malformed subject output, partial capture or read error, post-launch exception, actual output/deadline guard cleanup, and result-write failure. Each has a positive premise, intended class, external judgment, and independently checked terminal child status. Mocked cleanup alone is insufficient. The control suite also detects tool-identity map/parsed-output collisions, mixed-fixture commit/tree identities, an early exit that bypasses cleanup, publication of a success marker before durable completion, and a control that passes only because of a wrong preliminary failure. Keep expression, requires, and profile refusal controls distinct.

## 4. Handoff state machine

1. **Prepare:** validate safe paths, finite resource plan, sources/tools and exact input hashes; create fresh output space. Preflight failure launches no child.
2. **Verify:** run the exact independent command `verify-v2 <corpus-dir> --warrant <spec-path> --profile <profile-path> [--bindings <binding-path>]` through the qualified provider on the exact staged corpus/spec. The verifier command, sources and parser are source-pinned. Bindings may be omitted only for a corpus-only verification; a real-export scope requires the binding. Record argv, tool identity, raw streams, verifier exit, and reap. Do not regenerate or rewrite any run input. A positive subject run starts only after verifier success and verified verifier-child terminal disposition. Missing ownership or terminal proof blocks the next command.
3. **Subject:** run the real lane command through the same provider on those same bytes/profile. Preserve wrapper and subject statuses separately. Capture exact bounded raw streams and resource evidence. Require terminal wait/reap.
4. **Validate:** parse the manifest emitted by the subject from fresh output. Validate strict schema and join every identity/digest to this run. The host can validate/join but MUST NOT synthesize a passing subject manifest.
5. **Recheck and commit:** rehash inputs, sources, executables, tools, and emitted manifest. Commit complete success or failure evidence durably before reporting acceptance.

The verifier is not imported by the subject or external judge. The handoff accepts no caller proof boolean or subject self-reported PASS. The verifier result, subject child result, emitted manifest, and external judge result remain separately inspectable. VER04r lane manifests retain their existing closed schema unchanged. The handoff writes a separate companion evidence record that references the lane-manifest byte digest and joins it to the run; handoff fields MUST NOT be added to the closed lane manifest.

## 5. Outcomes, failures, and evidence durability

Preserve first detected failure as primary; append cleanup, recheck, parse, and reporting failures as secondary. Secondary failures never erase or replace the primary cause. Any cleanup, capture, identity, or evidence-commit failure invalidates acceptance.

Distinguish at least: prelaunch refusal (no child); verifier failure; launched subject failure; semantic/output refusal; resource/deadline refusal; incomplete execution (partial capture, identity drift, unknown child disposition); accepted; and evidence-persistence failure. A deadline before launch is prelaunch refusal. After launch it is a timeout requiring cleanup and terminal-disposition evidence.

Acceptance requires verifier, wrapper, subject, and supervisor statuses each to meet their role's required success value, plus independent external-judge approval; complete bounded capture; no limit trip; exact manifest-to-run match; stable identities; confirmed child reaping; and durable success evidence. A single wrapper or supervisor success cannot substitute for verifier or subject success. An earlier unrelated error cannot satisfy a later refusal control.

Durable evidence is required before reporting acceptance. After every launched-child failure, attempt a durable failure record after cleanup, including original and cleanup failures. Commit a complete record then atomically publish its final receipt/success marker; never publish a success marker before durable completion. If evidence writing fails, return an explicit evidence-persistence failure with original and cleanup failures preserved; this is not a reason to block reporting forever and does not erase the original cause. Do not claim a durable record that was not committed. A missing receipt is infrastructure failure, never PASS.

## 6. External controls

Every refusal control is judged outside the adapter, starts from an independently successful positive premise, changes one dimension, preserves unrelated identities, and asserts the exact refusal class. A nonzero exit or earlier unrelated error is not a kill.

Cover expression mismatch, requires mismatch, profile mismatch, snapshot, Warrant spec, cases/TFV/chunks, and binding mismatch; corpus regeneration drift; subject nonzero; malformed output/manifest; missing/partial stream including read error; post-launch exception; reporting failure; and a real enforced guard trip with owned-child cleanup. Include the tool-map/parsed-output collision, mixed fixture commit/tree identity, cleanup-bypassing early exit, premature success marker, and wrong-preliminary-failure controls. Exercise each intended refusal after an independently successful positive premise. Check verifier/subject status disagreement. Keep positive and negative source/commit/tree identities separate. Independently verify terminal/reap status for every launched-child failure.

## 7. Additive Go-v2 lane

Go v2 is additive to Go v1. Keep v1 parsing, outputs, bindings, and selectors intact while v1 has consumers. Implement the closed v2 profile and only explicitly supported IR levels; unsupported cases are classified not-live under VER04r, never silently passed.

The Go lane binds actual public exports through a verified compiled registry, including symbol, source path, and source digest. It enumerates or generates executions from the committed corpus, evaluates the profile semantics locally, compares real export results against the independently verified corpus, and emits a distinct v2 lane manifest from actual execution. Handwritten unit tests are not relabeled as generated Warrant evidence.

Update the build-tool selector for exact Go-v2 consumer inputs and add routing/missing-consumer controls while preserving Go-v1 selection and existing Rust/Python routes. Select/hash exact spec, profile, corpus, binding, runner/test producer, source files, and manifest inputs.

The first actual handoff positive MUST bind the existing canonical Board VM CRC real-export witness at its independently checked source/commit/tree identities. If that witness is not available as a current source-bound execution, re-establish it as a prerequisite; do not synthesize or infer it from verifier-only results. Only after that handoff path is qualified may the first Go adopter use board-vm-crc.warrant and its 256 singleton-byte cases against the real Go CRC export; its evidence is CRC-only. The #21326 Go SDK export currently lives in an unmerged warehouse packet, not main. Before implementation, that exact packet must be admitted or merged and its source hashes/dependencies rebound to the selected main commit. Assume no fictional current-main package or symbol.

## 8. Dependency order and limits

1. Review this contract and exact VER35/#21219 provider source, API, tests, and holds.
2. Qualify or minimally extend one existing provider with independent process, byte-capture, limit, cleanup, and reporting controls.
3. Implement and independently qualify the verifier-to-subject join and external controls.
4. Implement additive Go-v2 parser/IR, verified export binding, manifest, tests, and exact selector route; preserve v1.
5. Run the first real Go CRC export against the existing 256-case corpus.
6. Define a separate session Warrant contract and real-export transcripts before claiming Go session support.

Each stage has its own source/tool manifest, raw results, reviewer decision, tests, and run authority. Passing one stage does not transfer qualification to another. Fuzzing remains deferred. Capture-provider qualification does not establish public cgroup containment. This draft authorizes no implementation, build, run, PR, provider adoption, or release claim.
