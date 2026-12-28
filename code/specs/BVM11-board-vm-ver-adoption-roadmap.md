# BVM11 — Board VM Adoption into VER

**Status:** proposed staged roadmap; first bounded adopter is specified below.
**Scope:** connect Board VM's real public Rust and SDK surfaces to VER evidence
without widening what a corpus, analyzer, or proof actually establishes.

This specification complements [BVM10](BVM10-board-vm-verification-profiles.md).
BVM15 proposes the [portable development and deployment contracts](BVM15-board-vm-portable-development-and-shipping.md) that the adoption lanes can bind to, including fake-board composition, source frontends and native ejection.
[BVM17](BVM17-board-vm-durable-delivery.md) defines the shared logical frame boundary for transport providers and the durable outbox contract. Qualify each provider's framing and failure modes under the transport lane and keep offline delivery evidence with the host composition.
BVM10 is a review map for 29 registry classes and lane-local threats. It is not
a generated assurance report or a test suite. BVM11 schedules the work that
can turn named public operations into independently derived, run-produced VER
evidence. It does not replace BVM10, create another manual all-pass profile,
introduce a verifier, or authorize a release tier.

## 1. Evidence contract

Board VM adoption follows [VER04h](VER04h-warrant-derived-evidence.md),
[VER04i](VER04i-polyglot-warrant-evidence.md), and
[VER04r](VER04r-warrant-corpus-v2.md):

1. The Warrant document names real public exports and exact argument/result,
error, ownership, and state semantics. Bindings call the exported function;
they do not reimplement it as the subject.
2. Evidence values come from the run that executes the bound tests, in the
fields the existing evidence format actually defines. Regeneration, source
and fixture hashes, declared and observed row counts, and the independent
oracle are checked fail-closed. `--check` derives its expected generated
output from current Warrant and fixture inputs; it does not accept a
hand-entered result.
3. Every real-export evidence kind has a negative control that reaches the
same public boundary and makes the required suite fail. A model-only lemma is
separate: it checks a model invariant, has no subject negative control, and
earns no source evidence. Production-source mutation controls separately show
that a changed algorithm is detected. A subject suite that runs zero cases,
loses cases, never calls the export, or accepts a corrupted expected value
fails.
4. A label names its actual domain. A complete finite domain may be called
`full`/`exhaustive` only when the descriptor and execution cover every value
of that stated domain. A `bounded-set` is the defined edge set; a sample is
`sampled` with its count and seed. None of these labels means all possible
Board VM inputs unless that entire input type is the stated domain.
5. Keep model evidence, real-export evidence, native property/fuzz suites, and
proof evidence separate. No evidence from one Rust package or language lane is
inherited by another. An operation-level slice does not establish coverage of
all exports in its package, another Board VM layer, or the product.

### 1.1 Existing tooling constraints

The current native `warrant-grammar` evidence generator supports a no-fuzz
shape built from `vectors`, known `example` rows, and genuinely model-only
finite `claim` lemmas. Its registration at `warrant-grammar/src/evidence.rs`
emits table/example/lemma suites for that shape. A quantified subject claim
currently registers exhaustive, property, and fuzz suites together; filtered
or zero-iteration runs do not turn off fuzz honestly. Fuzz is deferred by
owner direction, so the first adopter MUST NOT use a subject `forall`, skip a
registered fuzz target, or call a partial run a clean package result.

The no-fuzz `vectors` route is the selected initial path. It is native Warrant
evidence, not the separate VER04r v2 corpus. The current v2 lowerer explicitly
refuses a Warrant `vectors` declaration (`warrant-corpus-gen/src/lower.rs`),
so neither its output nor its labels may be inferred from the native table.
Any later v2 migration needs its own accepted model/corpus shape and an
independent run. This roadmap does not add generator syntax or a second
verification tool.

The repository-wide compatibility regeneration test must load and pass
declared external tables for every bound package. Its focused repair is
specified in [BVM11h](BVM11h-board-vm-table-aware-v0-compat.md); it preserves
existing v0 goldens and generated v1 bytes without changing the evidence
generator.

The build graph and recursive input-hash closure for the native CRC adopter are
specified separately in [BVM11f](BVM11f-board-vm-protocol-provider-closure.md).
That proposal changes how the existing generator and its inputs are selected
and hashed; it does not change this adopter's Warrant or evidence contract.
The broader checked-in source-file inventory read by the Warrant grammar's v0
compatibility test is specified separately in
[BVM11i](BVM11i-warrant-grammar-reader-hash-closure.md); it does not extend the
CRC adopter's evidence or claim that every globally selected Warrant path is
hashed.

The current native table manifest reports its supported fields: per table
`cases`, `rows_pinned`, `table_sha256`, verdict and failed-row data; the run
manifest pins the Warrant and source hashes and evidence seed; negative
control rows report `caught_by`. It has no subject call count, transcript,
Git SHA, toolchain identity, or portable domain-label field. Do not add or
imply those fields for this adopter. Exact commit, toolchain, commands and
run outcomes belong in the exact-head CI/PR receipt; one-byte domain scope is
stated there and in this specification.

The external `code/scripts/warrant_negctl.py --expect-failure-id` grammar
accepts `example` and `exhaustive` IDs, not `table` IDs. The initial required
external negative control therefore targets the named published CRC example
with `flip-result-bit`; the generated table has its native manifest control.
An external table judge is optional only if an existing supported interface
can validate it without widening that ID grammar.

## 2. Board VM layer and surface inventory

The package/path inventory and analyzer source counts below are pinned to
`origin/main` commit `87f689c340f263048483d63fffbf0ffa268e98e6`. The analyzer
commands ran in the tool environment on 2026-12-03 UTC against package source
files at that same commit; the later BVM11 documentation commit is not part of
the scanned packages.

VER27 places the owned Board VM runtime at L5. BVM01/BVM02 and their Rust
implementations are input boundaries; the Warrant claims sit at L8, and
host/client/transport composition is L9. A Rust runtime claim is not a claim
about LLVM output, MCU instructions, silicon, timing, power, or physical HAL
behavior. Physical-board results must state board, firmware, toolchain, wiring,
and measurement assumptions separately; a fake HAL or loopback remains a
software test model.

| Layer | Current Rust public surfaces (source of truth) | Evidence to add, in order |
|---|---|---|
| Wire protocol | `rust/board-vm-protocol/src/lib.rs`: frame/wire/COBS/stream encode-decode; CRC-16; HELLO/CAPS, upload, RUN, ERROR, PING/PONG, tagged `Value` payloads; public protocol types and error enum | exact accepted/rejected codec semantics, byte and count boundaries, independent bytes oracle, all exported entry points and error variants |
| Bytecode IR | `rust/board-vm-ir/src/lib.rs`: module parsing/decoding/validation, operations, capability set, capability IDs, required-capability errors | opcode/operand domains, lengths/offsets, unknown/reserved values, stack/control-flow validation, required-capability and error/type mappings |
| Runtime and resource state | `rust/board-vm-runtime/src/lib.rs`: `Runtime`, `RunCursor`, `RunReport`, `Value`, bounded `ByteBuffer`, `Handle`, `BoardHal`; GPIO/time, bus, storage, network and other dispatch methods; handle-table and run-state transitions | exact per-operation result/error mapping, stack/handle limits, stateful sequences, ownership/freshness, partial-run/resume and stop/reset semantics; sequence driver evidence before sequence claims |
| Device and loopback | `rust/board-vm-device/src/lib.rs`: bounded frame admission/dispatch, protocol responses, program storage/run lifecycle, stream endpoint; `rust/board-vm-loopback/src/lib.rs`: real protocol/runtime with recording `FakeHal` and event trace | public request-to-response behavior, malformed-request no-mutation properties, trace/state expectations, same-path transport and runtime composition |
| Host builders and transports | `rust/board-vm-host/src/lib.rs`: module/opcode/payload/frame builders and CRC32; `rust/board-vm-client/src/lib.rs`: `RawFrameTransport`, client operations, reports and errors; CLI `src/sim.rs` exposes `sim://`; transport crates include serial, TCP, Bluetooth, stream, UART and USB CDC | exact wire equivalence, response/error correlation, caller buffer contracts, stream boundaries/timeouts, client ownership; public `sim://` is the existing loopback, not a new simulator model |
| HAL adapters and firmware | `board-vm-arduino`, `board-vm-esp32`, `board-vm-pico`, `board-vm-uno-r4` implement `BoardHal`; board firmware/target crates and physical toolchains sit above them | adapter contracts and capability declarations against real adapter methods; fake-HAL results are not physical evidence; per-target build/flash/test claims stay target-scoped |

These are representative public APIs; each adoption slice MUST inventory all
`pub` items in the target package and its public re-exports before declaring
surface coverage. Internal helpers, inline unit tests, fixture names, and
`required_capabilities.json` are not evidence that an export is checked.

### 2.1 SDK lane inventory

The 18 lanes below come from BVM10 and VER04i. The inventory distinguishes
existing package code from BVM04's intended host-SDK families. Presence of a
protocol wrapper does not imply that the VM runtime or an SDK exists in that
lane.

| Lane | Current Board VM package surfaces found on `origin/main` | Adoption state |
|---|---|---|
| Rust | Full protocol, IR, runtime, host/client, device, loopback, transports, HALs, firmware | First adopter; expand package by package |
| Python | `python/board-vm-native` Rust extension | Package exists; lane binding and Warrant manifest still required |
| Ruby | `ruby/board_vm` native extension and Ruby facade/session/transport | Package exists; lane binding and Warrant manifest still required |
| Lua | `lua/board_vm_native` Rust extension and Lua facade | Package exists; lane binding and Warrant manifest still required |
| C | `c/board-vm-protocol` codec | Protocol-only package; no VM SDK inferred |
| C++ | `cpp/board-vm-protocol` codec | Protocol-only package; no VM SDK inferred |
| TypeScript | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Go | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Java | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Kotlin | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| C# | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| F# | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Elixir | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Perl | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Haskell | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Swift | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| Dart | No `board-vm-*` package found | Missing implementation; queued only after package exists |
| OCaml | No `board-vm-*` package found | Missing implementation; queued only after package exists |

This is a source-tree inventory at the stated revision, not a statement about
unmerged branches or external repositories. BVM04's examples and golden-vector
layout remain an eventual cross-language goal; BVM09's current Rust consumer
does not make other-lane consumers live.

## 3. Delivery queue

Each row is a separate bounded change. The target's package spec and evidence
shape precede tests and implementation. The queue is an adoption roadmap, not
a claim that any row has passed.

| Order | Work | Gate / honest result |
|---|---|---|
| BVM-VER-01 | Rust protocol CRC first adopter: bind `board_vm_protocol::crc16_ccitt_false(&[u8]) -> u16`; run a 256-row singleton-byte TFV table generated independently in Python stdlib; include empty input and published `123456789 -> 0x29B1` examples; add a mandatory nontrivial model-only lemma comparing independently written CRC bit-step recurrences over the complete `U16` state domain | native table/example/lemma manifest from the actual run; `gen_evidence --check`; fixture regeneration check; independent expected bytes; required example fault control and native table control; isolated production-source mutants detected after regeneration. Credit only the one-byte input domain plus named examples and model lemma. No package report or tier |
| BVM-VER-02 | Complete Rust protocol public-surface map and Warrant binding | BVM09 `frames.tsv` and Python reference are useful seed vectors, not source-bound evidence by themselves. Add per-export Warrant cases, independent oracle checks, real generated manifest, full relevant finite domains and named malformed boundaries. State open ULEB and wire canonicality ambiguities until BVM01 resolves them |
| BVM-VER-03 | Rust IR decoder and validator | separate opcode/value/length domains, underflow/overflow and capability-refusal cases; bind actual exported parsing/validation APIs; preserve full vs `bounded-set` labels |
| BVM-VER-04 | Rust runtime scalar calls and resource state | first isolate stateless operations; then add Warrant sequence drivers for allocation, use, close, error and resume/stop transitions. The existing `Runtime` tests and `tests/validation.rs` are handwritten seeds; they do not supply a generated source-bound manifest |
| BVM-VER-05 | Device, host, client and loopback integration | actual frame → device → runtime → fake HAL traces, uploads and reports through public APIs. Bound the trace and protocol output; assert failures do not mutate state; keep simulator evidence labeled as loopback/fake-HAL |
| BVM-VER-06 | Transport crates and BoardHal adapters | Use the cross-adapter contract and adapter-mapping/capability-surface checklist in [BVM14](BVM14-board-port-contract-and-qualification.md); test one adapter/transport at a time with lane-appropriate fake hardware; separate host, target/toolchain compile, and physical evidence |
| BVM-VER-07 | Implementations in the remaining SDK lanes | one lane/package PR at a time, only where code exists. Each uses its own real export, lane-specific error/type/ownership suite, independent runner, source-bound manifest, negative controls and capability/runtime boundary. Missing SDK lanes stay missing; no Rust result is copied |
| BVM-VER-08 | Quantified CRC input claims and broader native property/fuzz evidence | blocked until a supported fuzz-deferred evidence path is approved and implemented in the existing VER tooling. Do not filter or set zero iterations to fabricate a clean run |
| BVM-VER-09 | v2 Warrant corpus adoption | separately design a corpus shape accepted by the v2 lowerer/oracle. Current v2 lowerer refuses `vectors`; a native TFV table is not a v2 corpus. No implementation until its source model, oracle, labels, binding, manifest, negative controls and regeneration checks are accepted |

The initial item is intentionally small enough to validate the source-bound
workflow before it is applied to stateful or resource-bearing operations. A
model-only lemma is mandatory because the native generator refuses a document
with no claims (`warrant-grammar/src/evidence.rs`). The lemma compares a
branch-form CRC bit transition with a separately expressed mask/XOR form over
all 65,536 `U16` states. It runs only those two models; it is model-only and
does not strengthen the subject result. A known-answer example is a concrete
case, not a proof over all byte strings. The 256 singleton rows cover exactly
the one-byte domain; arbitrary-length inputs remain open.

### 3.1 First adopter acceptance details

The first adopter reuses existing `warrant-grammar` constructs and build
plumbing. Put the pinned table under
`code/specs/fixtures/board-vm-crc16-v1/crc16-singletons.tfv`, with an
independent stdlib-only `generate.py`, its `--check` mode, and a provenance
README; WX-E resolves Warrant `vectors` from `code/specs/fixtures/` and embeds
the pinned copy under the generated harness. Keep this fixture separate from
BVM09's protocol corpus under `code/fixtures/board-vm/`.

The adopter MUST NOT invent a new Warrant construct or modify generator
semantics. A non-vacuous complete finite model-only lemma is required because
the generator refuses to emit a document with no claims. The two model
expressions state equivalent one-bit CRC transitions in independent forms and
are checked over all 65,536 `U16` states. The lemma contains no subject call,
is not run against the package export, and earns no source or package credit.
Confirm its exact expression is accepted by the existing grammar and
generator before authoring the adopter. The Warrant operation binds the real
CRC export as `Bytes -> U16` with the current `flip-result-bit` adapter fault.
The independent producer
computes one-byte CRCs with Python standard-library `binascii.crc_hqx` at
initial value `0xffff`, and checks the published CRC-16/CCITT-FALSE vector.
The empty-message result is pinned from the same independently specified
parameterization. Fixture bytes, unique table keys, row count, table digest,
and regeneration output are checked.

The native `warrant_negctl.py` invocation targets the published example ID
`warrant/board_vm_protocol/example/crc16_check` using a matching
`WARRANT_EVIDENCE_FILTER=/example/crc16_check` and
`WARRANT_EVIDENCE_FAULT=flip-result-bit`. The judge must observe the expected
failure. Do not pass an unsupported table failure ID. The generated native
table control is required separately. At least one temporary source mutation
of the actual CRC implementation (for example, changing the polynomial or
initial value) must be caught by the table suite; mutation results are receipts
from the run and are never checked-in pass literals.

The native run manifest records only supported source/spec hashes, seed,
test outcomes, `cases`, `rows_pinned`, `table_sha256`, verdict/failed-row data,
and negative-control `caught_by` values. Do not manufacture call counts,
transcripts, commit/toolchain fields, or portable domain labels. Record the
commit, toolchain, command, source revision and 256-row result in the
exact-head CI/PR receipt. `gen_evidence --check` belongs in both `BUILD` and
`BUILD_windows`; the independent fixture producer/check, native test target,
external example negative control, and table control are likewise wired into
the package's platform build recipes. The exact fresh-output driver and test
paths are `code/scripts/run_board_vm_crc_evidence.py` and
`code/scripts/test_run_board_vm_crc_evidence.py`. The driver launches a bounded,
shell-free child command with a scoped environment and must terminate the full
process tree on timeout before cleaning its owned temp directory. Reuse the
existing `warrant_negctl.py` example-ID judge; do not add table-ID grammar or a
new judge path. Register the Warrant, binding file, TFV, fixture producer and
tests, generated harness/table, run manifest, package build recipes,
fresh-output helper/test, `warrant_negctl.py` plus its
`code/scripts/tests/test_warrant_negctl.py` regression suite, and mutation
helper/test in the repository build tool's package-input matcher and digest
rules. Matcher tests
must prove those exact
paths route to `board-vm-protocol`, while lookalike fixture or script paths do
not match. Do not widen matching to all of `code/specs` or `code/scripts`.
Measure production-source line coverage with inline tests excluded: over 80%
is the floor and 95% is the target for the added evidence package/surface.
Coverage is not a correctness or proof label.

The production algorithm mutation check has two separate purposes. First,
test drift detection: `gen_evidence --check` checks the Warrant, binding,
pinned TFV and generated harness/table copies; an actual test run computes the
source hash in its run-produced manifest, and comparing that manifest with the
committed receipt detects source-only drift. Second, semantic discrimination:
run the existing generator `--check` against those immutable evidence inputs,
then copy the checked-in generated harness and package into an isolated
system-temporary directory, mutate the CRC polynomial or initial value, and
execute the unchanged harness against the mutated real export. The harness
itself does not embed a source hash. Independently compute `source_sha256` from
the copied `src/` tree using the `warrant-src-v1` framing defined in
`test-bootstrap/src/manifest.rs`, and require the actual mutant run's manifest
hash to equal that exact digest and differ from the committed source digest.
Require the unique table manifest row to be `fail`, `cases=256`,
`rows_pinned=256`, use the approved TFV SHA, and contain a positive `failed_rows`.
When `failed_ids` are present, validate their
entries against the table keys; CI mode may redact them to an empty array.
Require the exact published example row
to be `fail`, the mutant spec hash and evidence seed to equal the baseline, and
the same named table TAP failure in stdout plus the published example failure
accepted by the existing `warrant_negctl.py` judge. A generic nonzero build,
stale-hash refusal, compile failure, missing/malformed manifest, malformed
TAP, or failure reported only on stderr does not show that the oracle detects
an algorithm bug. The native table control already checks table fault
discrimination; do not add an unsupported table ID to the external judge.
Mutation runs use an exclusively owned system-temporary directory for source,
target, output and manifest, clean it on every exit, and never patch the
working checkout or use shared-prefix cleanup. The child process and all
started descendants must be terminated on timeout before temporary files are
removed. They must be safe in concurrent regular BUILD recipes.

## 4. Cross-cutting assurance requirements

### 4.1 Domains, types, errors and ownership

Every lane binding documents its exact host type and the model type it maps
to. Fixed-width aliases must identify their bit width and signedness; native
integer width is not assumed to match `U8`, `U16`, `U32`, `U64`, or `Bytes`.
Each lane gets its own argument-position type-confusion and conversion suite,
error mapping, panic/exception behavior, buffer aliasing/freshness, input
mutation, lifetime/ownership, and FFI escape-hatch checks where relevant.
These are not borrowed from Rust or from another wrapper lane. Tests of a
bounded descriptor tree report their descriptor and case count; boundary
samples do not acquire an exhaustive label.

### 4.2 Weakness scope

Each package review accounts for all 29 global registry classes and every
applicable lane-local weakness from
`code/specs/data/weakness-registry-v2/lanes/<lane>.json`. BVM10 lists the
global IDs. A package-specific table states the attacker-controlled boundary,
production symbols, bad outcome, required invariant, exact evidence, domain,
assumptions, and remaining gap for each row. Unrelated classes may be
`not-present` only with a concrete symbol-level scope argument; this is not a
closure. Registry `excluded` requires a live machine-checked rule; a manifest,
language reputation, source comment, or sampled corpus is not an exclusion.
`discharged` follows VER15a's evidence and floor rules. The first CRC slice
does not close CWE-20, CWE-400, or any other package row merely because the
CRC input table passes; keep its 29 global and lane-local rows open until each
has applicable evidence and a live checker.

At minimum, package threat review considers protocol deserialization and
validation (CWE-20/502), bounded lengths and resource use (CWE-400/190/407),
out-of-bounds access (CWE-125/787), path/process/network surfaces in host and
CLI code (CWE-22/78/89), output/log encoding (CWE-79/116/117), recursion and
algorithmic limits (CWE-674/1333/409), timing and entropy/cryptography
(CWE-208/330/327/326), concurrency/TOCTOU (CWE-362/367), and type/width
confusion (CWE-843/704). The package review must add applicable language-local
rows; this illustrative list is not the registry schema and does not replace
it.

### 4.3 Capabilities, jails and dependencies

`required_capabilities.json` is a declaration, not source evidence. The actual
Rust `ca-capability-analyzer --dir` lexical scans pass for protocol and host:
protocol scans one file (39,498 bytes) and reports `unsafe_code`, inline
assembly, foreign linkage, and FFI absent; host scans one file (182,273 bytes)
with the same summary but warns that `board-vm-ir` and `board-vm-protocol`
dependencies are unanalyzed (VER08a G-1). These results are scoped to the
scanned package sources. They do not prove dependency closure, Rust
standard-library behavior, build scripts, generated code, or hardware effects.
The separate `--check-module` runs fail because the expected generated
`src/capabilities.rs` is missing or differs from `required_capabilities.json`;
this is the module-consistency check, not a `--verify-cert` proof-certificate
run (no certificate verification was attempted). Exact invocations used
`cargo run --locked --manifest-path
code/packages/rust/ca-capability-analyzer/Cargo.toml -- --dir
code/packages/rust/board-vm-protocol` and the same command with
`--dir code/packages/rust/board-vm-host`; repeating each command with
`--check-module` produced the missing/different-module failure. The host
crate's declared protocol/IR dependencies and runtime/device adapter
dependencies require separate explicit review; one package run does not
recurse through them. Do not add hand-authored capability modules or
certificates to turn the check green.

Polyglot consumers need the per-language runtime capability conformance/jail
work tracked under CAP-RT-1xx before any sandboxed-runtime claim. A host-side
runner being sandboxed does not jail code executed by a child runtime. Rust
safe-code, a clean analyzer run, an empty capability declaration, or a fake
HAL does not close the runtime/physical assumptions. For native code, list
FFI/unsafe and target compiler assumptions. For device adapters, state exactly
which capability hooks have real implementations versus trait-default
refusals.

### 4.4 WIR, PIF, proofs and release language

No Board VM Rust-to-WIR front end, verified IR validator, lower-layer compiler
validation, or non-trivial proof chain is established by this roadmap. VER04h
proof rows that are unchecked stay unchecked. VER27's current WIR limitations
include incomplete theories and non-trivial miter gaps; a valid but
`trivial-miter-collapsed` certificate is not promoted. PIF/Lean kernel work for
logic gates does not imply a Board VM proof. Any future proof must name its
subject source, supported subset, assumptions, and kernel-checked obligation;
it must not rely on host integer behavior without a model.

Per VER31, evidence levels remain separate from release tiers. No profile,
single operation, percentage, bounded set, native table, proof artifact, or
manual review grants a Board VM `Tested`, `Bounded`, `Checked`, `Proved`, or
release-ready label. If a future package report is added, its output is
derived from run-produced, hash-bound manifests and the actual report checker.
Fuzz remains deferred and blocks any tier whose rules require the lane fuzz
rung; do not claim a complete release-ready tier while that prerequisite is
open.

## 5. Existing evidence and its boundary

`BVM09-board-vm-protocol-conformance-corpus.md` defines a Python-standard-
library reference and Rust test consumer for frames, payloads, and bounded
malformed inputs. Its fixtures are valuable independent oracle and seed
evidence for the protocol layer. Existing `protocol_corpus.rs`, inline
protocol/IR/host/runtime/loopback/device tests, and
`runtime/tests/validation.rs` are currently handwritten test paths. They do
not by themselves create a Warrant binding, generated source-bound manifest,
manifest checker, cross-lane execution receipt, or formal proof. Existing
runtime validation tests of `BoardHal` refusals are useful errors/adapter
seeds, but are not physical board evidence.

Use evidence status per operation and lane:

| Status | Meaning |
|---|---|
| `seed` | Existing handwritten test or corpus row; informative, not a generated Warrant result |
| `specified` | Warrant contract and independent model/oracle accepted; not yet run against a subject |
| `generated` | Warrant harness and fixture copies regenerate byte-identically; the actual test manifest is a separate run-produced artifact |
| `executed` | Exact package/lane/build/toolchain/source revision and observed results recorded in the actual run receipt; manifest fields remain limited to the current schema |
| `proof` | Separate machine-checkable obligation with its named checker and assumptions; never inferred from tests |

These words are bookkeeping for this roadmap and do not replace VER04/VER31
labels.

## 6. Verification strategy and bounded verification of the work

For each implementation row, verify in this order: the independently authored
oracle and fixture; byte-identical generator `--check`; complete table-row and
case counts supported by the actual format; positive real-export cases; required
negative controls; bounded source mutations; relevant lane type/error/
ownership suite; BUILD and BUILD_windows; and measured production coverage.
Run debug and release where arithmetic/panic behavior can differ. Existing
runtime suites may be run as separate regression evidence. Keep build, test,
coverage, mutation and analyzer receipts tied to the exact source revision.

Review the oracle author, implementation, and expected-output path for
independence. A source mutation that cannot be detected invalidates the
evidence path, regardless of count or coverage. Mutation operators and domains
are stated before execution; do not run unbounded or adversarial OOM tests on a
shared runner. Use safe small witnesses for resource-limit checks.

## 7. References

- [BVM00](BVM00-board-vm-architecture.md), [BVM01](BVM01-board-vm-protocol.md),
  [BVM02](BVM02-board-vm-bytecode-ir.md), [BVM03](BVM03-board-vm-rust-runtime.md),
  [BVM04](BVM04-board-vm-host-sdks.md), [BVM09](BVM09-board-vm-protocol-conformance-corpus.md),
  [BVM10](BVM10-board-vm-verification-profiles.md).
- [VER04h](VER04h-warrant-derived-evidence.md),
  [VER04j](VER04j-warrant-v1-extensions.md),
  [VER04i](VER04i-polyglot-warrant-evidence.md),
  [VER04r](VER04r-warrant-corpus-v2.md),
  [VER15a](VER15a-weakness-registry-v2-and-lane-matrices.md),
  [VER27](VER27-layered-validation-roadmap.md),
  [VER31](VER31-tiered-release-standard.md), and the current
  [VER-BACKLOG](VER-BACKLOG.md), [portable Warrant queue](VER-BACKLOG.d/portable-warrant.md),
  [polyglot testing tooling](VER-BACKLOG.d/polyglot-testing-tooling.md), and
  [logic-gates-everywhere](VER-BACKLOG.d/logic-gates-everywhere.md) shard.
- [BVM11h](BVM11h-board-vm-table-aware-v0-compat.md) specifies the shared
  table-aware v0/v1 compatibility test repair.

## Review record

- 2026-12-02: initial staged roadmap from the immutable source inventory at
  `origin/main` SHA `87f689c340f263048483d63fffbf0ffa268e98e6`. Analyzer runs
  executed in the tool environment on 2026-12-03 UTC against that source
  snapshot.
  The no-fuzz CRC adopter reuses current Warrant `vectors`, `example`, and
  model-only lemma constructs; no generator or verifier extension is proposed.
  BVM08 was already reserved for the virtual-board worktree (see
  `lessons.d/discover-specification-filenames-before-composing-numbered-names.md`);
  this roadmap uses BVM11. The first bounded slice and its limits require
  independent review before implementation.
