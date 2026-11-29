# HOS-D06-Rust — opt-in deterministic D-MEM ready/wait

## Purpose and boundary

Add deterministic fixed-latency service to the opt-in, precise flat-RAM
word-memory path from
[`HOS-D05-rust-precise-store-commit.md`](HOS-D05-rust-precise-store-commit.md).
The path covers only aligned, in-range RV32 `lw` and `sw` against one Core's
flat RAM. It has one outstanding in-order request, one configured positive
latency for both access kinds, no arbitration, and no service randomness.

Keep legacy Core constructors, load-only precise mode, precise word-memory
mode with default one-cycle service, generic Pipeline callbacks, public hazard
actions, and existing `CoreConfig::memory_latency` unchanged. In particular,
do not interpret `memory_latency`, `MemoryController` request queues, or cache
latencies as D-MEM service time. A proposed additive API is
`enable_precise_memory_accesses_with_latency(cycles)`, with the current
`enable_precise_memory_accesses()` remaining exactly its latency-one
compatibility case. Reject zero before changing Core state. The fixed positive
latency is selected before the first cycle and is constant for the whole run.

This is a timing/backpressure extension, not a general memory-system model.
It does not add byte/halfword or instruction-fetch requests, devices or MMIO,
cache-miss timing, write buffers, multiple outstanding work, reordering,
arbitration, multiple cores, interrupts, CSR/privilege semantics, trap
handlers, or OS boot. Existing EX preflight remains responsible for invalid
`lw`/`sw`; a faulting or squashed access never issues a D-MEM request.

## Cycle convention

Pipeline callbacks run after stage movement. If a valid `lw`/`sw` first enters
MEM in numbered Core cycle `M`, its MEM-entry callback issues one request and
completes service cycle one in `M`. A configured latency `L=1` is immediately
ready in `M` and adds no wait. For `L>1`, the request is not ready at the next
arbitration. It requires exactly `L-1` held cycles, completes at the end of the
last held cycle, and is ready before arbitration in release cycle `M+L`:

| Latency | MEM issue cycle | Held cycles | Ready after service | Release arbitration |
| ---: | --- | --- | ---: | --- |
| 1 | `M` | none | `M` | normal `M` transition |
| 2 | `M` | `[M+1]` | end of `M+1` | `M+2` |
| 3 | `M` | `[M+1,M+2]` | end of `M+2` | `M+3` |

The cycle where MEM issues the request is service cycle one, not a wait. Each
wait advances the Core/Pipeline cycle and trace count once. A wait is not a
second request, memory callback, WB callback, or retirement. Request
`ready_cycle` records the cycle in which service completes, not the subsequent
release-arbitration cycle.

For example, the published `go-riscv-dmem-ready-v1` fixture has input SHA-256
`800486ce328d06263a6e8626964c45ec2b50aff1edbdb48c6a09b401c1213356`, oracle
SHA-256 `3b49a95bc30a02a95cebd64f811419229c6e69c23f314d751a1298d69751d700`,
and three cases. Its latency-three `delayed-store-load` case issues store PC 8
in cycle 6, waits in cycles 7 and 8, becomes ready after cycle 8, and commits
at WB in cycle 9. Load PC 12 issues in cycle 9, waits in cycles 10 and 11, and
becomes ready after cycle 11. This shared Go corpus is a later independent
parity input; this Rust spec does not add its route or import its captured
trace as execution input.

## Cycle arithmetic and overflow

Core cycle numbers and request event cycles use signed 64-bit values. The
latency-taking API accepts a positive integer no larger than `i64::MAX`; reject
zero and values that cannot be represented before enabling the mode or
changing any Core state. Do not narrow a `usize` with a cast. Implementations
must use checked conversion and checked addition, never wrapping or saturating
cycle arithmetic.

For a request entering MEM in cycle `M`, both `ready_cycle = M + L - 1` and
`release_cycle = M + L` must be representable. The checked D-MEM step must
preflight this bound before calling `Pipeline::step_checked()` (which can
mutate stage state or invoke callbacks). Since a request may enter MEM on the
next step, compute its possible issue cycle with checked `current_cycle + 1`,
then preflight that value plus `L` before the step. If the bound cannot be
represented, return a distinct typed D-MEM cycle-overflow error before
mutating the pipeline, cycle count, callbacks, request/wait evidence, RAM,
receipts, or stats. Also reject a step whose next cycle itself is not
representable. Do not add variants to existing public exhaustive error enums;
use a new additive checked-step result/error surface for this mode.

While an older request is still holding MEM in the next cycle, no new request
can issue during that step; its release bound was already checked when it was
issued, so preflight only that wait cycle. On the release step, a younger
memory token may enter MEM, so preflight the possible next request before
allowing the older token to advance.

The existing infallible `Core::step()` signature remains source-compatible,
but callers using the latency mode must use the checked D-MEM step to observe
overflow. If `step()` is called at an overflow boundary, it must not wrap or
partially advance: return the unchanged stable snapshot and latch a terminal
overflow result accessible through an additive accessor. A subsequent checked
step returns that same terminal error without mutation. Tests set the private
cycle counter near `i64::MAX` to prove latency conversion, ready/release
preflight, and next-cycle overflow all fail before observable state changes;
the legacy/default one-cycle path retains its existing behavior.

## Request identity and lifecycle

Use the precise-store dynamic token identity `(PC, raw instruction, IF-entry
cycle)`. A loop can issue the same PC and word repeatedly. Request identity,
pending-store matching, wait evidence, and eventual request events must use
the dynamic identity, never PC/raw alone.

When an eligible valid `lw` or `sw` first enters MEM, issue exactly one
request containing that identity, PC/raw, wrapped checked word address,
access kind, issue cycle, and configured latency. At most one request is
outstanding. The held MEM token remains the same request until ready; it is
not canceled, replaced, reissued, or completed out of order. Record each
request and its completion once, and record the exact cycle of each wait.

For `lw`, sample the architecturally visible word at issue, after applying
the precise-store path's newest-older pending-store forwarding rule. Keep that
response attached to the MEM token until ready. At issue, the load value may
be stored in token-local fields, but it is not available to younger execution
while the request is pending. On release, the typed loaded word is available
before forwarding selection. A dependent consumer must receive the loaded
value, never the effective address or a stale ALU value.

For `sw`, request readiness is timing only. It does not change RAM or emit a
store receipt. Keep the checked pending-store intent and store-to-load
forwarding behavior from HOS-D05. The store commits flat RAM and emits exactly
one receipt only when that same token reaches WB after release. A following
load, including one that issues in the cycle where the older store occupies
the current WB slot before its Phase-5 callback, observes the pending older
store value.

An additive request-event accessor may expose each request's identity,
instruction, access, address, issue cycle, wait-cycle list, completion, and
ready cycle. Expose a distinct D-MEM wait count or equivalent so these waits
can be distinguished from ordinary data-hazard stalls; existing aggregate
stall totals may continue to include them. Do not add required fields to
`CoreConfig`, `CoreStats`, `PipelineToken`, or `PipelineSnapshot` if that
would break existing callers. The public precise-memory and legacy surfaces
remain source-compatible.

## Stage hold and callback ordering

The Rust Pipeline's existing `HazardAction::Stall` supports the necessary
classic behavior when the stall point is the WB index (`stall_stages = 4` for
IF/ID/EX/MEM/WB): it holds IF, ID, EX, and MEM tokens and bubbles WB. Use it
only from the opt-in precise D-MEM path; do not redefine generic stall callers.
This leaves the pipeline cycle order and ordinary callbacks unchanged.

During each D-MEM wait:

1. Keep IF, ID, EX, and MEM contents/identities and fetch PC stable. No
   younger fetch, decode, execute, or MEM-entry callback is repeated.
2. Do not invoke the pending token's MEM callback again. Update only its
   deterministic service state and wait evidence.
3. The token that entered WB in issue cycle `M` already completed its WB
   callback at the end of `M`. It remains in the pre-state WB slot at the
   start of `M+1`; the WB-index stall replaces that slot with a bubble without
   invoking WB a second time. No token enters WB during a held cycle, so no
   WB callback, architectural register write, store commit, or retirement
   occurs during the wait.
4. On release, ordinary stage movement resumes. The held MEM request advances
   to WB and receives its normal WB callback once. A younger memory token may
   enter MEM and issue its request in that release cycle after the old one is
   ready; there is still at most one outstanding request.

This control path uses the current exact scalar topology and its existing
stage-entry callback guard. If the implementation cannot preserve those
semantics without a new action, keep any new Pipeline action additive and
precisely test it; never change the legacy meaning of `HazardAction::Stall`.

## Interaction with precise faults and branches

In Rust, `Pipeline::step_checked()` asks the precise-fault selector before it
calls the Core hazard callback. Therefore a younger EX fault must not be
selected while an older MEM request is not ready. The Core fault selector must
defer that selection while the older request is pending; then the hazard
callback chooses the WB-index D-MEM wait. Otherwise the current Pipeline order
would let a younger fault overtake an older request.

When the older request becomes ready, its sampled load response or pending
store intent is already available. On the next step, an older valid memory
token must advance toward WB before the younger selected fault becomes
terminal. For an older store, WB commits RAM and emits its one receipt before
the younger fault outcome. A faulting or wrong-path memory operation has no
request, wait event, response, store intent, cache access observation, or
receipt. A taken branch held behind an older wait redirects only after the
wait is ready.

Address preflight remains at EX and is unchanged by D-MEM latency. Invalid
accesses do not start requests. D-MEM does not introduce new fault classes,
defer checking until readiness, or change the existing load/store fault
outcome precedence.

## Store/load/fault sequence examples

For adjacent same-address `sw; lw` with `L=3`, the older store first issues
and holds in MEM for two cycles. When it releases to WB, the younger load
enters MEM and samples the pending store value before the same cycle's WB
callback commits/removes that intent. The load then has its own two wait
cycles. Its result is forwarded to a dependent consumer only after the load
request becomes ready. The complete architecture state must equal the fresh
sequential RV32I result; timing is checked separately.

If an older valid store waits in MEM while a younger invalid `lw`/`sw` has
already faulted in EX, the selector remains deferred and the younger token
stays frozen. On the older request's ready cycle, the older token reaches WB
and commits if it is a store; the next fault-selection/drain transition then
reports the younger fault. The faulting operation has no request and the
faulting PC never appears in successful retirement.

## Independent validation

Use two independent oracles:

1. A test-only cycle arithmetic model derives request issue, service completion,
   exact wait cycles, and release cycle from configured `L` and observed
   MEM-entry cycle. It must not call production request, countdown, or wait
   helpers. Verify `L=1,2,3`, one larger latency (for example 8), and at least
   one second request. Assert token identity, IF/ID/EX/MEM/WB slots, fetch PC,
   request issue/completion counts, wait list, stale WB bubble, no callbacks or
   retirement during holds, and exactly-once WB commit on release.
2. A fresh sequential `Rv32ISimulator` provides only successful PCs,
   registers, and flat-RAM bytes. Compare complete architectural state for
   successful runs; for faulting runs execute the successful prefix only and
   compare that full state and typed fault. It must not predict cycles.

Do not use captured stage traces or expected timing events as simulation
inputs. Keep the existing D05 fixture unchanged and verify its default and
precise latency-one mode both retain the 16-cycle, nine-retirement
compatibility projection with zero D-MEM waits. The shared D-MEM fixture may
be used later as an external parity target after a fixture adapter and routing
are separately reviewed.

## Required evidence

1. Default/legacy constructors and `enable_precise_memory_accesses()` behave
   as before. The existing D05 fixture stays byte-for-byte unchanged; precise
   latency one adds zero waits and preserves its cycle/state projection.
2. For latencies 1, 2, and 3, assert the issue cycle, each wait cycle,
   completion boundary, ready cycle, and release arbitration. For one
   isolated operation, latency `L` adds exactly `L-1` waits and no other
   unsolicited bubble.
3. Hold and callback tests prove no re-fetch/re-decode/re-execute/re-MEM
   effect, no duplicate WB callback, and no retirement/store receipt on any
   wait. The stale already-retired WB token becomes a bubble on the first
   wait; the held MEM token reaches WB once after release.
4. A delayed `lw` followed by a dependent ALU operation proves the old
   load-use behavior before readiness and a typed loaded-value forwarding
   after readiness. The consumer matches the sequential oracle.
5. Adjacent same-address `sw; lw` and delayed store/load show that request
   readiness does not commit a store, the load sees the newest pending older
   value, and RAM plus one receipt change only at WB. Full state matches the
   sequential oracle.
6. An older pending load/store request plus a younger selected access fault
   proves the older wait has priority, commits any older store once on release,
   then selects the younger fault with no younger effect.
7. Wrong-path loads/stores issue no request and add no D-MEM waits. Include
   repeated PCs or a loop to prove request identity distinguishes dynamic
   instructions.
8. Keep fixture-style direct guests at no more than 32 instructions and
   bounded tests at no more than 400 cycles. Keep request/wait counters
   separate from architecture comparison; the event history is deterministic
   and each request completes exactly once.

## Deferred work

This slice does not model cache hit/miss timing or use the Core's existing
`memory_latency` field. It has one fixed ready delay, flat RAM, word accesses,
one core, and in-order completion. Side-effecting MMIO, cache arbitration,
write buffers, multiple outstanding requests, coherence, instruction-fetch
latency, and architectural traps need separate contracts and tests.
