# SAFEX26: Checked execution plans and SIMD compilation

## 0. Status, scope, and authority

Proposed; this document adds no implemented behavior or live safety claim.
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
