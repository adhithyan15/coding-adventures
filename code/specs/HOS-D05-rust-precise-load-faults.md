# HOS-D05-Rust — opt-in precise load-fault selection

## Purpose and boundary

Build on the checked-word `MemoryController` API and the existing fixture-side
Rust D05 pipeline adapter. Add an explicit opt-in mode that detects an invalid
`lw` before it can reach MEM, discards younger work, drains older instructions,
and reports one terminal typed load fault. The default `Core` constructor,
ordinary D05 fixture result, public token/hazard/snapshot layouts, and legacy
word accessors remain unchanged.

This is a bounded `lw`-fault slice, not a complete precise-memory mode. It does
not validate or fault `sw`, defer valid stores to WB, add D-MEM wait cycles,
model fetch faults, byte/halfword accesses, MMIO, privilege/CSR traps, or guest
trap handlers. Existing stores retain their MEM-time behavior; tests may use an
older valid store and a younger store to prove age ordering and suppression,
but no store-retirement guarantee is made.

## Address preflight and outcome

The opt-in path is limited to the current scalar IF/ID/EX/MEM/WB topology with
hazard detection and operand-indexed forwarding enabled. It must be enabled
before the first cycle. At EX, the Core computes the already RV32-wrapped
`u32` effective address from the decoded/forwarded base and signed immediate,
then validates the complete aligned four-byte word range without reading the
word contents. Reuse an internal checked-address helper behind
`MemoryController::read_word_checked`; the valid data read still happens in
MEM. `u32` addresses are widened to `i64` without sign extension before checked
RAM validation.

Only a decoded `lw` is faultable in this slice. The reported immutable outcome
contains the faulting PC, raw instruction, `load` access, wrapped `u32`
address, width four, and a typed cause for misalignment or out-of-range access.
An invalid load performs no data read or destination write. The outcome is
selected only when the identified dynamic load reaches WB after older work has
drained. It is not a successful retirement: the fault PC is absent from the
retired-PC list and completed-instruction count. After selection the Core is
halted; subsequent `step` calls do not advance cycles or change/re-emit the
outcome.

## Pipeline drain-hook design

Keep `HazardAction`, `HazardResponse`, `PipelineToken`, `PipelineSnapshot`, and
the existing `step` signature intact. Add a separate opt-in fault-selection
callback on `cpu_pipeline::Pipeline`. Before the ordinary hazard/forwarding
callbacks, a producer inspects the current stages and may return a selection
containing the execute stage index, the current token identity (`PC`, raw
instruction, and IF-entry cycle), and a caller-owned fault ID. The Core producer
returns a selection only for the EX load whose checked preflight failed. A
distinct validator callback must confirm that the ID is the currently pending
Core fault and that it belongs to the selected dynamic token; the Pipeline
cannot infer the caller's ID registry.

Before changing stage state, the Pipeline validates that the selected slot is a
non-bubble Execute token and that its identity matches. The separate validator
must accept the caller-owned ID; unknown IDs are rejected before any cycle/stat
update or stage callback. An opt-in checked pipeline-step entry point returns a
typed error for invalid selections; the existing `step` signature and default
path remain unchanged.

A valid selection takes a dedicated drain transition: discard all younger
slots before EX, stop further fetch, and advance the selected load and older
tokens by one stage. An internal sidecar marker follows that exact dynamic
token through later stages; do not add public fields to `PipelineToken` or
identify the dynamic instruction by `(PC, raw)` alone, since a loop can have
multiple in-flight instances with the same pair. When the marked invalid load
enters MEM, suppress `MemoryFn` for that token so it cannot reach the legacy
zero/no-op accessors or perform a second read. Suppress only the marked token;
older tokens retain their ordinary stage callbacks exactly once. At WB, invoke
the opt-in fault completion callback for the marked token, skip ordinary
register writeback and successful-instruction accounting for that token, and
halt the Pipeline. Ordinary older WB effects still occur once. With no selected
fault, the existing pipeline transition and callback order are unchanged.

Fault selection takes priority over a younger load-use stall. A taken branch
that discards an invalid load before it reaches EX must not select a fault. If
an older ECALL/HALT reaches WB before a younger pending load fault, the halt
wins and the load fault is not reported. These rules keep the result tied to
the oldest surviving terminal event.

## Required evidence

1. **Legacy isolation.** Run the existing canonical D05 test unchanged through
the default path: 16 cycles, 9 retirements, two forwards, one stall, one branch
flush, and the same register/RAM comparison with `Rv32ISimulator`.
2. **Load-fault age and atomicity.** Use a bounded program with an older GPR
write and valid store, an out-of-range or misaligned `lw`, a dependent younger
consumer, and a younger valid `sw` to a sentinel word. Assert the older GPR/store
remain visible, the faulting destination retains its prior value, the younger
register/store have no effect, the fault has the exact PC/raw/address/cause,
and the faulting PC is not retired or counted as completed. The fault must win
over the dependent consumer's ordinary load-use stall.
3. **Wrong-path load.** Put an invalid load on the path discarded by a taken
`beq`. Assert no fault outcome, no wrong-path retirement/effects, and compare
final architectural state to the sequential simulator's valid execution.
4. **Older halt wins.** Place an invalid load younger than an ECALL/HALT already
in flight. Assert normal halt is the terminal event and no load-fault outcome
is selected.
5. **Stable terminal state and fail-closed selection.** Assert a repeated Core
step after fault selection changes neither cycle count nor outcome. A malformed
fault selection (wrong stage, bubble, identity mismatch) or a validator-rejected
unknown fault ID must return an error before any stage callback, writeback, or
state mutation.
6. **Address boundaries.** Cover exact-end aligned word, one-past-end, unaligned
address, and a low address produced by RV32 wrap (`0xffff_ffff + 1 -> 0`). Use
manual expected fault records plus the independent sequential oracle on the
successful prefix; do not run the current panicking sequential memory accessor
through an invalid load.

## Limits and follow-up

The checked word API validates a memory access but cannot by itself stop a
pipeline. The opt-in drain hook supplies that control boundary. This slice
intentionally leaves valid stores at MEM and does not prove adjacent store/load
retirement ordering, precise store faults, or non-idempotent device behavior.
Those require a separately reviewed store-commit contract after synchronous
fault selection is established. D-MEM latency is also a later independent
extension; it must not change fault age/terminal rules defined here.
