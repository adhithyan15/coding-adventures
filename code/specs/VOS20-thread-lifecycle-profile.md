# VOS20 -- The Reduced Thread Lifecycle Profile

**Status:** Accepted reduced model and feasibility decision (2026-11-29). This
fixes the first reduced thread profile used to prepare VOS-C02c. Section 6
adds the K0 static kernel composition over it (VOS-022a): the kernel record,
the spine entries, ownership, and the boot ladder. Neither section defines a
shipped configuration or an implementation. The measured fixture is a scratch
artifact, not a component package or evidence manifest.

**Layer:** Kernel model and evidence profile. It refines the thread row in
[VOS04](VOS04-component-catalogue.md) and is a child of
[VOS00](VOS00-verified-os-program.md).

**Builds on:** VOS00 sections 4 and 8; VOS01 sections 1 to 3; VOS04 sections
1.3, 1.4, 2.2, 4, and 5; [VOS10](VOS10-scheduler-contract.md) for scheduler
inputs and its `Idle` result; and the D161 entry in
[VOS-BACKLOG](https://github.com/adhithyan15/coding-adventures/blob/5af50bbc46eaa021112e2e1fcdb692915d5af04b/code/specs/VOS-BACKLOG.md).

---

## 0. Decision and scope

The first thread lifecycle model has **T = 2 ordinary configured task slots**.
Both idle handling and kernel execution are outside this ordinary-task table;
no numeric sentinel is reserved in it. This is a reduced component profile,
not a statement about physical storage or a selected product configuration.
An eventual Boot-1 image also needs decisions and components for context storage,
system decoding, and trap decoding. No kernel entry has been composed or
proved here.

For the named first example, use `high0 = false`, `tag0 = false`, and
`tag1 = false`. The priority rank is the task ID: rank 1 has higher priority
than rank 0, so this example uses the identity ID-to-priority mapping and one
owner partition. The complete reduced leaf domain still quantifies over both
priority mappings and both tags for each task. The priority and tag descriptors
are static configuration and every lifecycle operation preserves them.

The priority map is explicit for both Boolean values:
`rank0 = if high0 then 1 else 0` and
`rank1 = if high0 then 0 else 1`. Thus `high0 = false` is the identity map
`ID 0 → rank 0`, `ID 1 → rank 1`; `high0 = true` swaps those ranks.

The first profile is static and has no pool instance, matching the no-pool H/S
thread-table rows in VOS04 section 7. This does not choose H or S as the shipped
profile. A later `B = 8` pool mapping and reservation is a separate composition
decision; there is no dynamic-pool entitlement in this model.

## 1. State and invariant

The abstract state has one lifecycle value per ordinary task:

```text
Life = Free | Runnable | Blocked | Running
ThreadState = (life[0], life[1], priority_map, tag[0], tag[1])
```

Its safety invariant is that at most one slot is `Running`. There is no
separate abstract `current` field: the `Running` value identifies the current
task. Priority and tag values are part of the configuration domain, not
lifecycle state to be rewritten by an operation.

The candidate concrete table representation uses three stored cell states per
slot (`Free`, `Runnable`, `Blocked`) and a private selector
`NoCurrent | Slot(0) | Slot(1)`. A selected `Runnable` cell abstracts to
`Running`; the other cells abstract to their stored state. The representation
invariant requires the selector, if present, to name a `Runnable` stored cell.
`build` and `alpha` are inverse on invariant states. The selector is an
implementation detail for the concrete table and is not an additional
observable abstract state field.

Production state is encapsulated. Only invariant-establishing constructors
and closed lifecycle operations may create or change it. Any ghost snapshot is
available only through the evidence feature and is interpreted under the
representation invariant, following the VOS02 pattern. The scratch host adapter
uses a public `Image` shape so the generated harness can materialize every
binder value; this is test-fixture plumbing, not the production API. Its
malformed raw values are outside the measured guarantees. VOS-C02i must check
private ingress, initialization, and closure before relying on the invariant.
No `InvalidState` result is added to the lifecycle interface.

## 2. Total deterministic lifecycle

Every operation is a total deterministic function over invariant states. All
byte task IDs are in its domain. For operations with an ID, range is checked
first: `t >= T` returns `OutOfRange` and leaves the table unchanged. A
well-ranged disallowed transition returns `InvalidTransition` unchanged. The
remaining cases are:

The `run` command type is `RunTarget = NoSlot | Slot(U8)`. At T = 2 this gives
one no-task choice and all 256 byte identifiers; it does not reserve a byte as
an idle sentinel.

| Operation | Successful result and abstract change |
|---|---|
| `init(cfg)` | All task slots are `Free`, no task is `Running`, and the supplied static priority and tag configuration is retained. |
| `create(t)` | If slot `t` is `Free`, change it to `Runnable` and return `Created(t)`. A non-Free slot returns `InvalidTransition`. The caller supplies the candidate slot; the leaf does not allocate an ID. |
| `exit(t)` | A live slot (`Runnable`, `Blocked`, or `Running`) becomes `Free` and returns `Changed`. If it was `Running`, no task remains current. A Free slot is invalid. Its configured priority and tag remain available for reuse. |
| `block(t)` | A `Runnable` or `Running` slot becomes `Blocked` and returns `Changed`. Blocking the `Running` slot clears current. A Free or already Blocked slot is invalid. |
| `unblock(t)` | A `Blocked` slot becomes `Runnable` and returns `Changed`. Any other state is invalid. |
| `run(NoSlot)` | If a task is `Running`, change it to `Runnable` and return `Changed`; with no Running task, return `Unchanged`. This represents a scheduler `Idle` selection without a task-ID sentinel. |
| `run(Slot(t))` | If `t` is already `Running`, return `Unchanged`. If it is `Runnable`, make it `Running`; a distinct prior Running task becomes `Runnable`; return `Changed`. Free or Blocked targets are invalid and preserve the prior current task. For `t >= T`, return `OutOfRange` unchanged. |

Every operation preserves both static descriptors. Operations that update one
slot preserve every other slot. For `run(Slot(t))`, the frame excludes both
the target and the prior Running slot, since both may change; every other slot
and all configuration fields are preserved. These are contract obligations,
not results inferred from the scratch implementation.

## 3. Entry boundary and composition limits

At a completed scheduler/spine entry boundary, the intended join conditions
are:

* every ID in the scheduler ready set names a `Runnable` task;
* a `Running` task is not in the ready set; and
* the `Running` task agrees with the task selected for resume, or there is no
  Running task when the scheduler selects `Idle`.

A named RR demonstration inserts IDs 0 and 1 and repeats dispatch/reinsert
four times. The existing leaf experiments observed `Run(0), Run(1), Run(0),
Run(1)` from round robin and `Run(1), Run(1), Run(1), Run(1)` from fixed
priority. This shows the selected policy affects the trace; it is not a proof
of a composed entry or a liveness property.

`block` is a leaf operation in this model. An entry that blocks must also
update exactly one wait structure to satisfy VOS04 invariant I3. Atomicity and
entry-boundary placement of blocking and yielding remain obligations of the
spine specification; no arbitrary interrupt-prefix claim follows from this
model. The idle context and kernel execution location are also unresolved
physical-layout decisions. VOS20's T = 2 boundary does not place them in memory.

## 4. Measured reduced-domain feasibility

The D161 scratch fixture encoded `init`, abstraction/build round trips, all
five lifecycle operations, independent error properties, and direct frame
checks. It used the complete reduced configuration domain (two priority
mappings and two Boolean partition tags), every U8 ID, and the 257-value
`RunTarget` domain (`NoSlot` plus every U8 ID). The Warrant parser, typechecker,
generator, and generated Rust target accepted it. The test profile was run with
`cargo test --config profile.test.opt-level=3`; this was not `--release`, so
the test profile's normal overflow checks and debug assertions remain enabled.

| Binder family | Raw values | Values satisfying the state invariant |
|---|---:|---:|
| `Config` for initialization | 8 | 8 |
| `ThreadState` for alpha/build round trip | 128 | 120 |
| Concrete `Image` | 216 | 120 |
| `Image × U8` for one-ID operations | 55,296 | 30,720 |
| `Image × RunTarget` | 55,512 | 30,840 |

There are 23 claim-bound exhaustive obligations: initialization (1), alpha and
round-trip (2), operation projection/frame (10), and direct error/frame (10).
The run executed 1,107,136 raw exhaustive candidates. Counting only candidates
whose table-state binder satisfies the invariant gives 615,128
**invariant-valid candidates** across those claims. That count is not a count
of non-vacuous assertions: error and frame properties have their own
preconditions. The full harness retained all byte IDs and all target values;
no binder was sampled or hidden by a range guard. The largest per-claim raw
product is 55,512, below both VOS04's 262,144-case component budget and the
general 400,000-case evaluator limit.

The positive generated suite used 4,096 property cases, 5,000 fuzz iterations,
and 64 negative-control fuzz iterations per claim/operation as declared in the
fixture bindings. It passed 105/105 reported test points (the 23 claims'
exhaustive/property/fuzz rows plus the generated operation-level controls),
in 161.50 seconds with 621,588 KiB maximum RSS. A separate exhaustive
counter run took 64.96 seconds with 288,448 KiB maximum RSS. All 23
claim-filtered `warrant_negctl.py` commands passed; each used an operation-
scoped wrapper fault and an exact `/exhaustive/<claim>` filter. The internal
generator groups some controls by operation and stops at the first caught
claim, so those controls are adapter-integrity checks, not a semantic lifecycle
mutant suite. The 23 external controls took 0.07 to 0.37 seconds each, with a
maximum measured RSS of 23,496 KiB. The timings and counters are feasibility
measurements only.

Scratch input provenance:

* Warrant spec SHA-256: `8229d28577765bca041f02a5a356584460ee750491827436fdb9207da34f04b5`
* `evidence.bindings` SHA-256: `7dcaaead04d2f693c14f33a3e0d2a9bfd9f10a3588ced77a4cd794dffb71c000`
* `src/lib.rs` SHA-256: `5ca60f9867a343056177ea26a9a11242dd54a0697fd83beefce474de1f5fbaf1`
* 23-row `sabotage.plan` SHA-256: `c74469e9f2b03e5345de42737c3246c65e331b2db53b3d7bff5e169d1e88c536`
* Generated harness SHA-256: `b87d2e616b1f0fe49f734e4884267cecb1262f12dd482ea28aaf5ca2f08e7054`

The generated-harness hash is for the generator output used in the full
positive suite and external controls, before scratch-only helper code was
appended for the separate invariant-domain counter.

The scratch crate and full logs remain under `/tmp/vos-d161-spike` for this
review. They are not checked in and do not satisfy a component BUILD, a
canonical evidence manifest, a contract lemma gate, or a source-level proof.

## 5. Gates and deferred claims

The candidate table is not yet established as an R1 implementation. Its
operations branch on an ID to access the selected fixed field, and the private
current selector is scalar. The scratch `valid` helper also reads the selected
cell before the operation; the production implementation must rely on private
invariant-preserving ingress and init/closure rather than silently charging
that validation read on every operation. The exact Rule 5 access accounting,
step bound, compiler lowering, and two-slot frame remain C02i review gates.
This feasibility profile does not prove a runtime-indexed access bound.

VOS-C02c may define the deterministic total transition relation and its
safety/canonical laws for this reduced X1 shape without claiming shipped-shape
X2 evidence. VOS-D068's strategy in VOS01 section 4.1 requires a separate future
shipped-shape host property/fuzz run and per-trap image monitor, joined to the
same source/build and configuration identity; none is implemented here.
Its independent lemmas must cover initialization, legal transitions, error
outputs, frame, closure, and configuration mapping with semantic mutants; the
scratch wrapper faults do not discharge those obligations. C02i remains gated
on its implementation and evidence prerequisites, including the D101, D021,
and D005 work where that tooling is needed. D068 must still distinguish X1
from any shipped X2 configuration.

**Defer VOS-C02a (`thread-any`) for this first reduced model.** VOS00 rule 4's
default remains: every interface gets a most-general `-any`. The exception is
only for the deterministic T = 2 lifecycle model and the first static profile
specified here. No system theorem may rely on a universal thread-any
implementation while it is deferred. This exception provides no liveness,
progress, nondeterministic scheduling policy, SAT certificate, X3 result,
compiled-code result, or completed-kernel claim. Revisit it before a profile
that needs nondeterministic thread transitions or a universal spine theorem.

A later `B = 8` pool profile must specify the mapping between pool IDs and
thread slots, its ownership/reservation invariant, and the closure obligations
for allocation and exit. It is outside this static profile. Boot-1 composition
also requires the context, system-decode, and trap-decode decisions; no such
image is selected here.

## 6. K0: the kernel record, entries, ownership, and boot ladder (static family)

K0 is the first static kernel composition over this profile: the T = 2
thread table of section 1, one scheduler ready set, and one owner partition
(VOS04 rule 11: the spine proves each applicable row closed under each
spine entry over the `-any` models; VOS-022a states the record, the entries,
and the obligations — the proofs themselves are later VOS work).

### 6.1 The K record

```text
K = (threads, ready, owner, config)
threads = ThreadState            -- section 1: (life[0], life[1], priority_map, tag[0], tag[1])
ready   = set of U8              -- the scheduler ready set: task IDs selected to run
owner   = partition tag          -- the single owner partition of K0 (tag0 = tag1 = false)
config  = (priority_map, tag[0], tag[1])  -- the static descriptors of section 0
```

The priority map and the tags are configuration, not lifecycle state: every
entry preserves them (section 2), and no operation rewrites them. K0 has no
pool instance, no wait structures, no protection domains, no timers, and no
capability space: rows of VOS04 rule 11 that name those components do not
apply to K0 (section 6.4), and no K0 theorem may assume them.

### 6.2 The spine entries

The spine entries over K0 are the section 2 operations plus the boot entry,
each a total deterministic function on invariant K states:

| Entry | Abstract effect |
|---|---|
| `boot(config)` | `threads = init(config)`, `ready = {}`, `owner` set from the tags; the only entry that establishes the invariant from nothing |
| `create(t)` | section 2 `create` on `threads`; on success the created ID joins `ready` |
| `exit(t)` | section 2 `exit` on `threads`; the exited ID leaves `ready` |
| `block(t)` | section 2 `block` on `threads`; a blocked ID leaves `ready` (the wait structure it would join does not exist in K0 — section 6.4, row I3) |
| `unblock(t)` | section 2 `unblock` on `threads`; an unblocked ID joins `ready` |
| `run(target)` | section 2 `run` on `threads`; `ready` unchanged (selection reads the set, it does not rewrite it) |

`owner` is written only by `boot`. Every other entry preserves it. An entry
that returns `OutOfRange` or `InvalidTransition` leaves the whole K record —
threads, ready, and owner — unchanged.

### 6.3 Entry-boundary join conditions

At a completed spine-entry boundary the section 3 conditions hold, lifted to
the K record:

* every ID in `ready` names a `Runnable` slot (VOS04 I1);
* no `Running` slot is named in `ready` (VOS04 I2);
* the `Running` slot, if any, agrees with the task selected for resume, or
  there is none when the scheduler selects `Idle`;
* every ID in `ready` belongs to the `owner` partition (VOS04 I9, K0 case).

### 6.4 Which rule-11 rows K0 carries

A profile uses the rows whose components it contains (VOS04 rule 11). K0
contains `sched` and `thread` only:

* **I1** (ready is a subset of Runnable) — carried; closed under every entry
  of section 6.2 by construction of the join/leave rules.
* **I2** (running is not in ready) — carried; same closure.
* **I9** (every id an instance hands out belongs to that instance's owner
  partition) — carried in the K0 case: the single `owner` partition owns
  both slots, and `create` hands out only IDs the owner holds. The
  no-sharing-across-tags half is vacuous with one partition and becomes an
  obligation the day K0 gains a second one.
* **I3** (a Blocked thread is in exactly one wait structure) — **not
  carried**: K0 has no `ep`, `sem`, or `timer` component. A blocked ID in K0
  is in *no* wait structure; the row's K0 reading is "blocking removes the
  ID from `ready` and records nothing elsewhere," and the full I3 becomes an
  obligation on the first profile that adds a wait structure.
* **I4, I5, I6, I7, I8, I10, I11** — **not carried**: each names a component
  K0 does not contain (`prot`, `timer`, `cspace`, `psched`, `pt`, `pool`).
  They are listed here so the exclusion is explicit, not an oversight, and
  each becomes an obligation on the first profile that contains its
  components.

### 6.5 The boot ladder

```text
reset → boot(config) → create* → run* → …
```

`reset` is not an entry: it is the physical precondition that `boot` requires
(memory the image may write, no live state). `boot(config)` establishes the
K invariant from nothing and is the only entry that may run on a
non-invariant state. After `boot`, only the section 6.2 entries run, and the
section 6.3 join conditions hold at every boundary. The ladder has no
trap-decode, no context switch, and no second privilege level: those are
Boot-1 decisions (section 5), and a K0 image never includes them.

