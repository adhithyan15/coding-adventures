# SAFEX26: Checked execution plans and SIMD compilation

## 0. Status, scope, and authority

The reference-only selection interface in §2.1, checked literal-plan preparation
in §2.2 and bounded VM instruction inspection in §7.1 are implemented as initial
M1 slices. The initial scalar K1 bulk executor and per-call reports in §3.1 are
implemented. Opt-in portable CPU block execution in §3.2 is implemented;
SIMD evidence is specific to inspected and executed target artifacts. General
optimization and per-pattern native compilation remain proposed. No new general
safety or performance claim is live.
It extends [SAFEX21](SAFEX21-pattern-vm.md), preserving its checked-construction
boundary, matching policies, operations, and evidence distinctions. The
implementation sequence is [SAFEX30](SAFEX30-simd-frontends-implementation-plan.md).
Paper claims and experiments are governed by
[SAFEX29](SAFEX29-paper-evidence-and-corpus-study.md).

The existing `safex-vm` owns a public tree IR, private instructions, validation,
lowering, a Pike interpreter, and optimized helpers. Its start scanner already
uses compiler-vectorizable chunk loops. It has no general pattern-specific
native-code backend. Merely finding vector instructions in that helper is not
evidence that this specification is implemented.

## 1. Architecture and invariants

Every frontend supplies `safex_vm::Pattern`; raw native code, unchecked bytecode,
and frontend claims of SIMD eligibility are not execution authority. The engine
validates the IR and constructs the reference program as today. After semantic
admission, a VM-owned planner MAY construct an additional execution plan.

```text
source -> frontend -> Pattern -> existing checked construction
                             -> reference Program + checked ExecutionPlan
                             -> reference / bulk routines / native backend
```

Equivalent validated computations with the same policies, limits, and target
capabilities MUST have the same optimization eligibility regardless of source
language. Planning MAY use facts retained from the validated tree while lowering;
it MUST NOT depend on a source-language name or unvalidated annotation. Ordinary
frontend changes are unnecessary when a new execution backend is added.

`Program`, its semantics, and its accounting remain the reference. The initial
plan is private; no serialized public bytecode ABI is introduced. Existing IR
versioning remains authoritative. Expansion into general parsing, new regex
semantics, automatic fallback to another regex engine, and a JIT are outside
the initial scope.

## 2. Plan contract

A plan records its version, reference-program identity, policies, target feature
requirements, operations, entry/exit correspondence, source/IR origins, scratch
admission, and eligibility/refusal reasons. Implementation MUST establish these
fields through checked constructors or a plan validator. A plan for a different
program, policy, or incompatible target MUST be refused before execution.

The planner has finite work, node, emitted-operation, table-byte, and scratch
limits. Running out while planning selects the reference backend under `Auto`;
an explicit native-compilation request returns `PlanLimit`. This optional
optimization failure MUST NOT turn a previously accepted pattern into a semantic
refusal. Malformed internal plans are typed invariant errors, never silently
accepted. Plan storage MUST be included in a stated admission model before
allocation; it MUST NOT consume the match workspace invisibly.

Initial planner defaults are 1,000,000 planning steps, 65,536 plan operations,
4 MiB of retained plan/table bytes, and 1 MiB of emitted native code per pattern.
Each limit is separately configurable only within a documented ceiling. K1/K2
require no additional input-sized scratch; fixed scratch is priced explicitly
against the existing workspace admission. Checked arithmetic is required before
pricing or allocation. A future profile needing different storage must amend
this contract and supply exact/one-under admission tests.

Requested modes are `Reference`, `Auto`, `BulkRequired`, and `NativeRequired`.
These are proposed API semantics, not existing exported names. Required modes
refuse unsupported eligibility/targets; they never claim to run native code
after falling back. `explain` records selected mode, eligibility reasons, target,
and whether execution was reference, precompiled bulk, or emitted native code.
Tracing initially uses reference execution and reports that choice explicitly.

### 2.1 First implementation slice: selection without accelerated execution

M1a adds `ExecutionMode`, `ExecutionBackend`, immutable `ExecutionInfo`, and a
`BackendSelector` interface. `CheckedPattern::set_execution_mode` uses the
default selector; `set_execution_mode_with` accepts a caller-supplied selector
for policy and fault tests. The selector sees only the requested mode and a
read-only description of implemented backends, never the program or input.
Its proposal is independently checked against implemented support and the
request's requirement before configuration changes. Refusal leaves the previous
selection intact. The callback is used during configuration, is not retained,
and never runs in the per-character matching loop; caller-provided callback
work/panics are outside the VM's match budget, just as other host callbacks
require their own contract.

Initially only `Reference` exists as an executable backend. Legacy compilation
uses `Auto` and reports `Reference`; explicit `Reference` also succeeds.
`BulkRequired` and `NativeRequired` return a typed unavailable-backend error.
A selector that declines, proposes an unavailable backend, or violates the
request is refused; a selector cannot add code or authorize an executor.
Stable error codes are `SFX-EXEC-001` (unavailable), `SFX-EXEC-002` (requirement
not met), and `SFX-EXEC-003` (selector declined).

`execution_info` is a snapshot of configuration, not an executable plan,
instruction trace, measured speed result, or proof of kernel entry. Reference
execution includes the existing qualified helpers, including the starting-byte
scan; it does not claim every underlying machine instruction is scalar.
This slice adds no program identity token, target feature detector, allocated
plan, fake SIMD provider, optimizer budget, or changes to logical `Usage`.
Full plan validation and native execution remain later M1/M2–M6 work.

### 2.2 Initial checked literal plan

The next M1 slice prepares a private K1 plan without enabling execution. It
recognizes the actual validated reference program: `WholeText`, no capture
slots, start-of-text assertion, one or more ASCII `Char` instructions,
end-of-text assertion and `Match`, with no intervening instruction. Equivalent
IR trees with that program shape receive the same eligibility. The plan carries
an owned contiguous literal and immutable version/count/profile metadata, bound
to its owning immutable checked program; it is not a transferable execution
handle or native artifact. No CPU width, feature probe or GPU operation is part
of the semantic IR or this plan.

K1 admission also checks the complete reference header: supported VM ISA 1,
empty class/switch/scan/look tables, no obliging/history flags and zero capture
slots. An instruction-only check is insufficient: for example, a zero-repeated
scan can leave stop tables that affect constructor workspace even without a
Scan opcode. Such programs remain valid reference computations but are outside
this initial optimization profile. The header check MUST name every Program
field without an omitted-field pattern, forcing review when the schema grows.
It MUST NOT automatically adopt a newer reference ISA's cost schedule.

`prepare_bulk_plan` uses default providers. `prepare_bulk_plan_with` injects a
`PlanBuilder` proposal and a separate `PlanStorage` provider. Builder facts
contain only checked ISA version, instruction count and literal length. The
engine independently validates the proposal against the actual program facts;
a provider cannot introduce instructions or execution authority. The storage
provider receives only a byte count and transfers an empty owned buffer. The
engine checks its length/capacity before filling it with the private literal.
No provider receives source, input or capture payloads; none is retained or
called during matching. Their own work, allocations and panics are outside VM
match budgets and require a host contract.

`PlanLimits` bounds instruction inspection and retained literal capacity, each
defaulting to 65,536. Check the instruction cap before shape inspection, then
eligibility and literal length before callbacks. Check proposal metadata before
asking storage. Refuse a nonempty buffer, insufficient capacity or capacity
above the configured literal bound before writing it. The bound describes
retained buffer capacity, not allocator metadata or arbitrary host-provider
peak allocation. Default storage uses fallible reservation.

Typed failures use `SFX-PLAN-001` through `SFX-PLAN-007`, respectively for the
instruction cap, unsupported shape, literal cap, declined builder, mismatched
proposal, refused storage and invalid storage. Every refusal preserves any
previous plan and execution selection. Success exposes only a `BulkPlanInfo`
snapshot; §3.1 separately enables explicit bulk selection once its executor exists.
Preparation does not change matching, captures, logical usage or budget failures.
Tests must demonstrate shape/extent/Unicode/capture refusals, equivalent lowered
forms, exact/one-under limits, malformed proposals, every storage fault, callback
order/counts, prior-state preservation and unchanged reference behavior.

## 3. Initial compilation profiles

K0 is the unchanged interpreter. K1 admits a nonempty ASCII literal under
`WholeText`, exact case, with no captures, context, equality, or extra branches.
K2 adds `WholeText` repetition of one ASCII set, minimum at least one, no internal
captures or other nodes, and an admitted finite or unbounded maximum. These are
narrow initial profiles, not a claim about broad coverage. Their exact reference
instruction shapes and charge schedules MUST be asserted before activation.

K1 compares bounded blocks and identifies the first differing byte. K2 classifies
blocks and identifies the first nonmember, while enforcing length bounds.
ASCII is an established region property; non-ASCII input follows a specified
reference exit or refusal-equivalent path. No vector load may read outside the
supplied slice or permitted budget window. Tails and small inputs use bounded
scalar execution. Empty-capable patterns are initially ineligible.

Later profiles MAY include search, boundary captures, keyword sets, delimiter
scans, and mixed regions. Each requires a committed amendment establishing
branch competition, entry/exit shape, nullable behavior, capture reads/writes,
input direction, assertions, line semantics, and memo effects. Advancing one
thread in bulk while another can win is not an admissible shortcut.

### 3.1 First scalar bulk executor and per-call reports

M2 first executes the prepared K1 plan with a portable scalar routine. This
is opt-in: compilation and preparation retain reference execution. After
successful preparation, an explicit `set_execution_mode(BulkRequired)` (or
`Auto`) may select the implemented bulk backend. Support is derived from the
owning plan; a selector cannot enable a missing profile. `NativeRequired`
remains unavailable. Explicit Reference always runs the interpreter. Preparing
or failing to prepare a plan still leaves selection unchanged.

K1 permits only Boolean matching and find. Preserve existing input/operation
admission and the shared output conversion/result-byte limit. Before scanning,
enforce and report the reference workspace model; fewer actual allocations do
not change that logical model. Removing allocation points can remove allocator
failures: equivalence of logical budgets assumes required reference allocations
succeed, and is not a claim of identical process/OOM behavior.

The exact K1 event schedule is: one work charge for the start assertion,
initial live-thread admission with peak one, then decode before work for every
tested scalar. A matched final literal byte executes one end-assertion work
charge; only an exact whole-text match executes the final Match work charge.
Empty/short inputs do not execute the end assertion. Matching a proper input
prefix fails the end assertion without decoding the trailing scalar. A
non-ASCII mismatch consumes one scalar decode, not its UTF-8 byte length.

For literal length n, completed usage is: short matching prefix k<n gives
work1+k/decodek; first mismatch j gives work2+j/decode1+j; a proper input prefix
gives workn+2/decoden; an exact match gives workn+3/decoden. These formulas do
not replace ordered boundary checks. Retain the same counters after a refusal,
including the first failing resource when several limits are exhausted.

`find_reported` and `is_match_reported` return `ExecutionOutcome<T>` with the
typed result, logical Usage even after failure, and an immutable per-call
`ExecutionReport`. Report actual executor entry, not just selected configuration;
pre-execution admission failure has no entered backend. Count scalar character
tests made by the bulk literal routine separately from logical usage; zero
does not mean the interpreter did no work. Reports contain no raw input/captures
apart from the ordinary requested match result. They use no global counter,
clock or host observer. They do not certify CPU instructions or optimality.

The trace-only `visited` diagnostic explicitly runs the reference instruction
program regardless of selected matching backend, and is documented as such.
Ordinary BulkRequired matching cannot silently route to the interpreter.

Evidence includes a finite semantic/event model, exhaustive small literals and
inputs, work/decode cross-products, workspace/live-thread/input/result limits,
Unicode mismatches, exact/proper-prefix outcomes, and receipt entry checks.
Owned test-only rule parameters inject reversed charge order, omitted end
assertion and omitted live-thread admission; controls must detect each fault.
Complete BUILD/lint/frontend/policy/security qualification precedes release.
This slice establishes no SIMD emission or performance improvement. Vector
blocks are a separate M3 implementation under this same computation profile.

#### 3.1.1 ASCII scalar comparisons without full Unicode decoding

For the checked K1 profile, a scalar comparison MAY inspect one input byte
instead of decoding a complete UTF-8 scalar. Initially, and after every equal
ASCII byte or all-equal block, the position is a valid UTF-8 boundary. A byte
below 128 represents exactly that scalar; a non-ASCII leading byte cannot equal
an ASCII literal byte. On mismatch, charge exactly one logical decode/work
pair and do not advance into the scalar. Never mask or fold the high bit.

Check EOF before charging a missing scalar. For an existing byte, preserve
decode-before-work ordering and admit both before the actual byte load and
comparison. Counters remain logical reference events, not counts of physical
Unicode-decoder instructions. Span/end/result handling and all other profile
restrictions remain unchanged. No CPU width, ISA or frontend change is required.

Evidence MUST cover every valid UTF-8 leading-byte region against all ASCII
literal bytes, resource boundaries and unchanged scalar/block/reference results
and usage. An owned high-bit-folding fault must be detected for both a false
match and a changed typed-error prefix. Full package/native qualification and
measured enabled/disabled comparisons precede release.

### 3.2 Opt-in portable CPU block execution

M3 adds a private portable CPU mismatch-mask kernel, separate from Pattern IR,
plan facts and future GPU lowering. `CpuBulkOptions { allow_blocks: false }`
is the initial default. An explicit option setter enables block comparison for
an already selected K1 bulk executor; it changes no pattern semantics, eligibility
or selection requirement. Scalar ablation uses the same binary and plan.

The private kernel accepts two bounded 16-byte arrays and returns a 16-bit mask:
bit i is set exactly when byte i differs. Safe Rust source is retained under
`forbid(unsafe_code)`. Actual compiler vectorization is an artifact property,
not guaranteed by the option name or by Rust source. CPU width and kernel
strategy belong to this backend; frontends and semantic IR carry neither.

After workspace/start/live-thread admission, enter a block only if both input
and literal have 16 remaining bytes and all 16 logical work/decode charges fit.
No kernel call occurs across a possible budget refusal. Zero mask consumes 16
matching ASCII bytes. Otherwise consume `trailing_zeros(mask) + 1` logical
scalars and return no match. Atomically commit only that consumed prefix; do
not overcharge then roll back. A false block does not require scalar replay.
Insufficient bounds or budget use the existing ordered scalar tail. End
assertion and Match still execute as separate events after a fully equal literal.

The Unicode argument is specific to K1: every byte before the first mismatch
equals an ASCII literal byte, hence is a complete scalar. The first differing
byte starts the next valid input scalar and costs exactly one decode even if
that scalar is multibyte. Do not advance or construct a span into its interior.
Equal blocks advance only through ASCII boundaries. Byte loads never cross the
supplied slice, even when a Unicode sequence crosses a block boundary.

Per-call reports add completed block-kernel invocation counts and a fixed
kernel identity only when the function actually ran. Counters identify portable
kernel calls, not CPU ISA instructions. Combine them with independently inspected
symbol/range disassembly and exact artifact/source/compiler/target identities
before claiming actual SIMD. A kernel present in a binary with zero calls is not
execution evidence. This is precompiled bulk execution, not per-pattern AOT.

Evidence includes every 16-bit mismatch mask, byte/lane cases, longer literal
boundaries, Unicode around boundaries, scalar/reference/blocked comparisons,
budget cross-products and zero-call refusal checks. Injected owned test rules
must detect ignored mismatch masks and block entry without sufficient budget.
Complete package qualification and independent security review remain required.
Native measurements include hits, early/late misses, short/proper prefixes,
varied lengths, setup costs and actual reports. Preserve slower cases and
distinguish static instruction counts, wall time and hardware counters. Missing
counter data is not measured. No fixed speed target or global optimality claim
is introduced; automatic default activation is a later evidence-based decision.

### 3.3 Outcome-only length rejection and truthful observations

The first CPU diagnostic identified avoidable work in ordinary `find` and
`is_match`: they compute exact usage and discard it, even when a checked K1
whole-text ASCII literal cannot match the input byte length. This slice MAY
omit that unobservable accounting only after proving that no relevant runtime
budget can fail. It changes no returned usage contract or allowed operation.

After operation/input admission, the shortcut requires the owning prepared K1
plan, actual Bulk selection, and differing literal/input byte lengths. For a
literal of N bytes, independently check the complete worst-case N+3 match-work
and N decode schedule with checked arithmetic, the reference workspace model,
and a live-thread limit of at least one. The corrected ISA/header restrictions
of §2.2 remain mandatory. If any proof is unavailable, execute the existing
ordered metered path; do not bypass an earlier typed failure. A negative result
allocates no match, so it does not consume result bytes. Hits and equal-length
inputs keep the current matcher and result-byte conversion. No IR, CPU width,
provider callback, dependency or host service is added.

The collection requirement is a private per-query policy, separate from pattern
semantics or CPU options. Ordinary calls do not copy discarded observations.
Use one query core with statically selected receipt projections for no receipt,
usage, execution report, or both; these are closed pure implementations, not
host callbacks in the matching loop. The owning bulk dispatch reuses its
workspace/start/live admission. A checked remaining N+2 work/N decode bound
after the start event is equivalent to the complete N+3/N bound above. Keep
first-failure ordering when the remaining proof fails, and avoid a second
backend/plan/workspace inspection on the normal equal-length path.

Existing `*_with_usage` and `*_reported` APIs MUST retain their exact logical
resource counters and first-failure prefixes. Ordinary `find`/`is_match` can use
the outcome-only strategy while preserving their result and typed errors. The
additive `find_observed`/`is_match_observed` APIs return an
`ExecutionObservation<T>` containing only that actual strategy's typed result
and `ExecutionReport`, without a fabricated Usage value. Ordinary calls use the
same strategy. Reports expose `bulk_length_rejected()` only after the shortcut
actually executes; it reports Bulk entry with zero scalar tests/block calls and
no kernel ID. Admission failure has no executor entry. Explicit Reference and
an absent plan cannot use this shortcut. Detailed reported queries may perform
more work than an outcome-only query; neither is a trace of another call.

Faults use owned private test rules, never global mutation or invalid native
code. Tests MUST detect omitted fuel admission and false kernel receipts.
Extend the independent finite/seeded result/error differentials to ordinary and
observed APIs. Cover exact/one-under work/decode/workspace/live/input/result
limits, reference selection, absent/ineligible plans, operation admission,
ASCII/Unicode length differences, equal-byte-length Unicode and unchanged
reported usage. Native conformance and timing MUST observe the ordinary
strategy through its own observation API rather than substituting a detailed
reported query's receipts. Record setup, target, artifact identities, short and
long hits/misses, unchanged paths and any regressions. Keep default backend and
CPU block selection unchanged; no fixed speed or coverage target is introduced.

## 4. Three distinct execution implementations

1. The scalar reference establishes semantics and logical accounting.
2. Precompiled bulk routines select efficient implementations using plan data.
   Safe compiler-vectorizable Rust is the initial implementation route.
3. An AOT backend emits pattern-specific native code. Initial target: x86-64
   with an explicitly declared SSE2 baseline for K1/K2; wider ISAs are separate
   optional profiles. Assembly/disassembly must establish actual vector
   instructions. Selecting a precompiled routine is not described as emitted
   per-pattern SIMD code.

The AOT backend MUST first inventory the repository's assembler/backend tools.
Scalar floating-point SSE support alone is not packed-byte SIMD support. A
separate narrow emitter is permitted only through the repository's spec-first,
dependency, host-capability, and review rules. Generated code size, generation
work, relocation/table bytes, and artifact compatibility are bounded.

The portable core retains `forbid(unsafe_code)` and zero runtime dependencies.
Native invocation, target discovery, compiler subprocesses, filesystem output,
or executable memory belong to explicitly scoped adapters, with the smallest
declared authority. This specification grants no dependency exception or host
capability. The initial AOT demonstration links generated kernels into a test
artifact through a reviewed adapter; new runtime patterns remain on portable
paths unless compiled ahead of time. Dynamic code loading and JIT execution
require a separate specification and are not implied by AOT acceptance.

## 5. Observable equivalence and budgets

For every admitted profile, accelerated/reference execution MUST agree on:
result versus no match; complete spans/captures; match priority; allowed
operations; UTF-8 and empty-match behavior; logical `Usage`; and the first typed
resource failure, including its priority relative to other failures. Native
instruction count is not the logical work unit.

Input windows and scratch/output storage are admitted before access/allocation.
A block crossing a logical failure boundary MUST use an established method,
such as a bounded reference tail, to reproduce the reference failure. It is
insufficient to charge a whole block and report a later failure.

Conformance compares ordered resource-event prefixes, not only final sums.
Moving a decode charge ahead of a work charge can change the first failing
resource even if totals agree. Bulk/native profiles must establish the same
failure order, including near-boundary exit before observable block effects.

The existing start skip is a precedent for constant-cost skipped positions.
Whole-prefix filtering can bypass partial matches with varying work; candidate
completeness alone does not establish accounting equivalence. Altering public
accounting is a versioned semantic change, outside this specification.

## 6. Required evidence and release gates

Before enabling each profile: an independent finite semantic model; asserted
reference instruction/charge schedules; exhaustive small-domain checks; seeded
differentials; exact/one-under limits; short inputs/tails; Unicode boundaries;
mode and target incompatibility controls; and negative controls that the tests
demonstrably detect. Native results, scalar oracles, and emitted-code inspection
are recorded as different evidence levels. Proofs, when supplied, name their
domain, assumptions, and implementation correspondence.

Existing VM BUILD configurations, fuzz/trace checks, formatting, Clippy, policy,
and independent security review remain required for runtime release. Native
profiles also require native/reference conformance on the actual target.
An unavailable target is `not run`, never a native pass.

Performance evidence includes enabled/disabled ablations, preparation and AOT
costs, code size, scratch memory, eligible/ineligible populations, short/long and
sparse/dense benign inputs, hits/misses, and both existing frontends where their
computations agree. No fixed speed threshold is specified. Regressions are
published and can keep a profile disabled. Capture-allocation and context costs
are investigated separately; scanner improvements cannot be credited with
removing those costs.

## 7. Interfaces, faults, and execution evidence

Planning/eligibility, backend selection, execution, target description,
instruction inspection, and measurement have separate narrow interfaces.
Default implementations are supplied at the composition boundary. Pure core
logic does not acquire filesystem, clocks, process execution, or CPU-probing
authority to make inspection convenient. Per-byte kernels may remain statically
specialized; interfaces do not require virtual dispatch inside their hot loops.

Fault injection uses explicit owned test providers and constructor/configuration
arguments, not monkey patching or global process mutation. Tests cover declined
selection, inconsistent backend proposals, unavailable target/adapter, stale
artifact identity, resource refusal, and invalid reported bounds. Faulty native
machine code is not executed to test metadata refusal. Trusted execution is
enabled only after the relevant conformance and admission obligations pass.

Evidence has explicit levels: configuration selected; executor entry observed;
artifact bytes emitted; instructions independently inspected; actual target
execution measured. A selected label or disassembled unused function does not
prove that its SIMD instructions ran. Observations bind program/plan/artifact
identity, target, mode, entry/fallback reason and instrumentation method. An
injected fake observer or executor is labeled simulated test evidence.

The host-side instruction-inspection interface accepts an artifact identity and
bounded bytes/handles, and returns instruction offsets, lengths, mnemonics,
operands and required ISA features, or an explicit unavailable/error result.
Native artifact manifests expose expected kernels/entry ranges for comparison.
Disassembly and actual entry/trace measurements are separate records. No raw
input or capture text is needed in an execution event.

Instruction optimality is an experimental question: compare alternatives under
equivalent contracts, record code size and actual cycles/throughput and available
hardware counters, and explain target-specific tradeoffs. Fewer instructions or
wider vectors alone do not establish optimality. Missing counters/inspection
tools are reported as not measured; they are not zero or passing results.

### 7.1 Initial VM instruction-inspection interface

The next inspection slice exposes `CheckedPattern::inspect_instructions` with
an injected `InstructionVisitor` and `InspectionLimits`. It visits the actual
validated VM program in increasing program-counter order, returning an
immutable `VmInstruction` containing PC, opcode name, modelled program weight,
and reference thread charge. It exposes no raw literal, class contents, input,
capture text, mutable instruction, or executable-code constructor. Thread charge
is not a hardware instruction count, and context/scan costs can be charged
elsewhere during execution. The VM ISA version and total/visited counts are
reported separately from those per-instruction values.

The default inspection cap is 65,536 delivered records. Limits are checked
before the next callback; zero and one-under limits produce
`SFX-INSPECT-001`. An owned visitor can return `InspectionRefusal`, producing
`SFX-INSPECT-002` with no later callbacks. Error metadata records the PC, total
instruction count and delivered count (including the refused record for a
visitor refusal, excluding an undelivered record for a cap). A successful result
means the complete VM instruction sequence was delivered.

Inspection is explicit, readonly and allocation-free in the core. Visitors are
not retained, not called by matching, and responsible for their own allocations,
work, I/O and panics. Finite caller limits cap core visits; they do not meter
arbitrary host callback work. Inspection success/refusal cannot alter pattern
selection, matching, captures or `Usage`. These are VM instructions, not native
machine-code disassembly or proof of kernel entry. A native-artifact inspector
remains a separate interface when that backend exists.

Required tests cover order and exact metadata, repeatability across modes,
zero/exact/one-under limits, each refusal position, no later callbacks, and
unchanged matching/usage after inspection. No raw payload should appear in the
instruction records or errors. This inspection slice does not complete checked
plan identity, accelerated execution, or actual native observation.

## 8. Future GPU lowering: architecture requirement, not an executor

The shared checked pattern IR MUST remain independent of CPU vector widths,
registers and instruction sets. It MAY feed a future GPU backend through a
separate target-specific representation. Frontends MUST NOT need to emit GPU
operations or rewrite an equivalent pattern for eligibility. This requirement
adds no GPU implementation, device authority, dependency approval or live claim.
It does not extend the current public selection enum or make `NativeRequired`
a GPU request. An explicit GPU contract and target identity are required first.

SIMT presents individual threads; GPU hardware groups their execution and may
mask inactive lanes when paths diverge. It is related to SIMD, but a CPU vector
instruction selection strategy is not a GPU lowering strategy. Neither model
automatically parallelizes the sequential dependencies of a pattern.

### 8.1 Proposed initial profile and semantics

A first GPU design SHOULD investigate bounded batches of independent records
with an already checked pattern, independent per-record budgets and bounded,
buffered outputs. This is an investigation profile, not an eligibility promise.
It MUST state encoding, extent, winning-match priority, span/capture capabilities,
memory/output bounds and reference correspondence. Recognition, selected spans
and full captures are separate output contracts. Results MUST be associated with
their original record even when device completion is reordered.

Shared atomic fuel across racing threads does not establish deterministic
reference charge/error ordering. A profile advertised as equivalent MUST retain
the reference's logical resource-event prefixes and first typed failure for
each record. A different batch-wide contract requires an explicit separate API
and specification; it MUST NOT silently weaken existing operations. Refuse an
unsupported profile or choose reference execution before observable effects.
Device failure, cancellation and partial completion MUST be distinguishable
from logical VM resource errors; outputs cannot be silently treated as complete.

### 8.2 Host boundary and faults

Device description, bounded compilation/artifact validation, scoped buffer
allocation and transfer, submission, completion/synchronization, cancellation,
inspection and measurement require separate narrow injectable interfaces.
Pure semantic/planning code MUST NOT discover devices, load drivers, allocate
device memory or acquire process/filesystem authority implicitly. Authority is
declared and attenuated at the application adapter boundary. Buffer handles
carry bounds, ownership and lifecycle; asynchronous completion cannot outlive
the required owned storage or expose freed storage.

Fault providers MUST cover unavailable or wrong devices, stale artifact/target
identity, allocation/transfer/output refusal, submission and asynchronous
completion failure, cancellation races and reordered completion. Invalid native
code is not executed as a fault test. Simulated providers test interface behavior,
not real GPU correctness or performance. Native driver/JIT dependencies and any
code-loading authority require separate review; the CPU AOT scope is unchanged.

### 8.3 Evidence and instruction quality

Bind program/policy identity, artifact, compiler options, GPU target, loaded
binary and driver/JIT context. Distinguish selection, submission, completion,
inspected native instructions and observed execution paths. CUDA PTX is an
intermediate representation; PTX presence is not native SASS inspection or
evidence that vector paths ran. Other GPU platforms require their corresponding
artifact and execution evidence.

Report kernel time separately from complete-call latency, including packing,
transfers, launch, synchronization and output materialization. Measure short and
long records, batch sizes, residency assumptions, divergence, memory efficiency,
register pressure/spills and scalar/CPU fallback where applicable. A fast kernel
does not establish an end-to-end improvement. GPU regex execution and capture
extraction already have precedents; no novelty follows merely from this target.
