# HOS-D05-Rust — opt-in precise word-store commit

## Purpose and boundary

Add a separate opt-in precise flat-RAM memory mode to the Rust scalar
five-stage `Core`, building on the reviewed checked-word API and the
load-fault drain path. In this mode, a valid `sw` becomes a pending intent in
MEM and changes architectural RAM only when that same dynamic instruction
reaches WB. A younger `lw` in MEM must forward from the newest older pending
store to the same aligned word before the older store's WB callback commits.
The new mode also checks `sw` addresses before MEM and reports a terminal
typed store access fault through the same age-ordered pipeline drain contract.

Keep `Core::new`, `Core::new_with_operand_forwarding`, the existing
`enable_precise_load_faults` behavior, legacy store-at-MEM behavior, and public
Pipeline token/snapshot/hazard layouts unchanged. Introduce a distinct opt-in
entry point for the combined precise word-load/store mode. It must require the
existing scalar IF/ID/EX/MEM/WB topology and operand-indexed forwarding and be
enabled before the first cycle. The existing load-only mode remains available
with its current behavior. No cache-latency or wait cycles are added here.

This slice covers only aligned in-range word `lw` and `sw` to one flat RAM.
It does not implement instruction-fetch faults, sub-word accesses, devices or
MMIO, cache timing, arbitration, write buffers, multiple outstanding requests,
multiple cores, privileged traps, CSR updates, interrupts, or OS boot. D-MEM
latency/readiness remains a later independent extension.

## Dynamic identity and pending store intent

PC and raw instruction bits alone do not identify a dynamic instruction in a
loop. Use the existing IF-entry cycle carried in `PipelineToken::stage_entered`
with PC and raw instruction to identify one in-flight operation. The identity
is private Core bookkeeping; do not add required fields to public token,
snapshot, or hazard structs. The same identity must be used when the store
intent is created, matched at WB, and recorded in its receipt.

At EX, compute the effective address using RV32 modulo arithmetic:

```text
effective = uint32(base) + uint32(sign_extend_32(immediate))
```

Validate alignment and the entire four-byte word range with the checked
`MemoryController` address helper. Exact-end access is allowed. Invalid `sw`
must be selected before it reaches MEM, produce a store access fault with its
PC, raw instruction, wrapped address, width four, and typed cause, and cause no
RAM write, pending intent, or commit receipt. A taken branch that discards an
invalid store before EX must not select a fault.

For a valid `sw`, EX computes the forwarded store value and checked address
without mutating memory. When that dynamic token first enters MEM, append one
pending intent containing identity, PC/raw, wrapped address, and the 32-bit
value. MEM does not call `MemoryController::write_word` in the opt-in mode.
The intent is pending only until that exact token reaches WB. At WB, commit
the complete word to flat RAM once, remove the matching intent, and append one
immutable commit receipt containing instruction identity, PC/raw, address,
value, and the current Core cycle. Receipt order is WB commit order. Repeated
terminal steps must not recommit a store or append another receipt.

The pending collection is bounded by the in-order pipeline: at most the
store currently at WB and the next store entering MEM can coexist briefly
because MEM callbacks run before Phase-5 WB. Do not support multiple
outstanding operations or reorder commits. Any duplicate identity, missing
intent for a valid retiring `sw`, or repeated commit must fail closed in the
opt-in path rather than silently writing RAM twice.

## Load forwarding and same-cycle MEM/WB ordering

Pipeline callbacks run after stage movement. In the overlapping cycle, the
older store occupies the current WB slot after that movement, but its Phase-5
writeback callback has not run yet. The younger load's MEM callback runs first.
Preserve this order and resolve the overlap through pending state rather than
reordering generic Pipeline callbacks.

When `lw` enters MEM, check pending intents for the exact aligned word address
and choose the youngest older intent. The MEM stage is in-order, so every
pending store visible to a younger load is older; use the dynamic identities
and insertion age rather than PC comparison. If no matching pending store
exists, perform the checked RAM read. The returned word is the load result
passed to ordinary WB. In particular, for adjacent `sw; lw` to one address,
the load's MEM callback sees the store intent while the older store is in the
current WB slot awaiting its Phase-5 callback; it obtains the new value before
that callback commits and removes the intent. A following load then reads the
committed RAM value.

This mode supports only word `sw`/`lw` forwarding. Mixed widths, partial
overlap, atomics, and accesses to side-effecting devices are excluded.

## Fault and branch age ordering

Use one selected terminal memory-fault path for invalid `lw` and `sw`, with an
access kind that distinguishes load from store. Preserve the existing
load-only `load_fault_outcome()` contract; add a generic precise-memory
outcome or an equivalent additive accessor for callers that need to observe
either access kind. Do not silently reinterpret the existing load result as a
store result.

The oldest surviving fault wins. Selection discards younger IF/ID work,
stops fetch, and drains older instructions. An older pending store that reaches
WB during a younger selected load fault commits once and has one receipt before
the fault becomes terminal. A younger store must never create an intent,
commit, or receipt after that fault is selected. An invalid wrong-path store
discarded by a taken branch produces no fault. If an older ECALL/HALT reaches
WB before a younger pending memory fault, the existing older-halt rule wins
and no younger fault outcome is reported.

Faulting stores are rejected at EX before the MEM-entry callback. A selected
faulting token must not reach either the store-intent path or the ordinary
memory callback. Older valid MEM callbacks and WB effects continue exactly
once during drain. No state rollback is used.

## Cache observation boundary

The current Core writes the cache hierarchy at the MEM callback and writes
flat RAM there as well. In the opt-in mode, separate these effects: preserve a
single cache access observation at MEM for each valid store request, but make
the architectural RAM mutation and store receipt happen only at WB. Cache
contents, counters, replacement state, and predictor observations remain
microarchitectural and are not part of the architectural sequential comparison
or the store receipt. Invalid or squashed stores must not reach the MEM cache
observation. Do not claim cache timing or precise rollback of microarchitectural
state.

The existing constructors and load-only mode retain their current MEM cache
and RAM behavior. The new mode must not alter generic Pipeline callback order.

## Required evidence

1. **Legacy isolation.** The default Core still passes the existing D05
   fixture and its exact trace, including 16 cycles, 9 retired PCs, the same
   registers/RAM, two forwards, one load-use stall, and one redirect flush.
   Existing `enable_precise_load_faults` tests and behavior remain unchanged.
2. **Adjacent same-address `SW; LW`.** Initialize `x1=55`, `x10=128`, and
   RAM[128]=7. Run `sw x1,0(x10); lw x2,0(x10); ecall`. Assert the load sees
   55 from the pending store before WB commit; the store has exactly one
   receipt at its WB cycle; final `x2=55` and RAM[128]=55. Compare successful
   retirements, all 32 registers, and the complete configured RAM against a
   fresh sequential `Rv32ISimulator` run.
3. **Faulting store atomicity.** Test misaligned and out-of-range `sw` against
   preinitialized sentinel bytes. Assert exact typed store fault identity,
   unchanged destination state and RAM, no pending intent, no receipt, and no
   successful retirement for the faulting PC. Cover exact-end aligned store
   success and RV32 wrapped effective-address behavior.
4. **Age-ordered effects.** Use an older valid store followed by an invalid
   load and a younger store. The older store commits once before the load
   fault; the younger store has no intent, RAM mutation, cache access, or
   receipt. Compare all registers/RAM after the successful prefix with the
   independent sequential oracle, stopping before the invalid load.
5. **Wrong-path store suppression.** Place an invalid or valid store on a
   taken branch's discarded path. Assert no store fault for the invalid case,
   and no MEM access, intent, RAM write, cache observation, or receipt for
   either case. Compare the target-path final registers/RAM with sequential
   execution.
6. **Receipt uniqueness and ordering.** Include multiple valid stores to the
   same word. Assert each successful store has one receipt at its own WB
   cycle, receipt order equals in-order WB order, the final word is from the
   youngest completed store, and repeated terminal `step` calls neither
   advance nor emit another receipt.
7. **Fault identity and terminal precedence.** Cover an older pending store
   draining before a younger invalid `lw`, plus an older ECALL/HALT that wins
   over a younger invalid store. Assert exact retired PCs/count, selected
   access kind, no faulting store intent, no younger effects, and stable
   terminal result.
8. **Bounded differential.** Keep direct programs small (at most 32
   instructions, at most 200 cycles). Use a fresh sequential simulator for
   successful programs and the exact successful prefix for faulting programs;
   compare every architectural register and configured RAM byte. Do not use a
   captured pipeline trace as execution input or as the semantic oracle.

## Deferred D-MEM readiness

This store-commit slice adds no wait cycles. It leaves latency at one and
preserves the current pipeline cycle count for programs without hazards. The
later Go D-MEM contract and `go-riscv-dmem-ready-v1` fixture are reference
material for a separately specified request lifecycle, not a dependency of
this implementation. When readiness is added, request completion remains a
timing event; a store still changes RAM and emits its architectural receipt
only at WB. An older pending MEM wait must dominate a younger selected fault,
and a delayed load must expose its typed result before release-cycle
forwarding. No claim of D-MEM parity is made here.
