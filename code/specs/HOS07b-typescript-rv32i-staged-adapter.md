# HOS07b — TypeScript RV32I staged Core adapter

**Status:** implemented as a bounded package and external fixture verifier.
This document specifies the next bounded step after HOS07a's operand-indexed
Core contract. It adds no browser view, build route, or cross-language cycle
parity claim.

## Goal

Run one real RV32I byte program through the existing TypeScript five-stage
`Core` and its actual `Pipeline` callbacks. Adapt the repository's existing
`RiscVDecoder` and `RiscVExecutor` to `ISADecoder`; do not decode or execute a
second instruction language in the adapter. Use `RiscVSimulator`'s existing
instruction-at-a-time engine as an independent architectural comparison.

The proof is limited to the operations in the named D05 fixture: `addi`,
`sw`, `lw`, `beq`, and the fixture's `ecall` termination. It demonstrates
instruction fetch, real decode and execution, typed register forwarding,
load-use interlock, branch redirect/flush, MEM store/load, WB register commit,
and x0 behavior. It does not implement a general RV32I-to-Core adapter.

## Exact input identity and dependency

The input is the existing `go-riscv-d05-v1` case:

- `id`: `dependent-store-load-branch`
- `input.json` SHA-256: `fcf69bf2c614f0119c10c2b5d8a1b742c2bf9c1e7d847650ee6c09e736930744`
- Program bytes, little-endian: `13003006930000001301000823201100930110008321010063841100930230061382110073000000`
- Initial data memory: 32-bit word `42` at byte address `128`
- RAM size: `256` bytes; entry PC: `0`; instruction budget: `100`

The implementation uses the exact fixture at that path. Do not copy the
expected trace into the package or use it as execution input.

The program initializes x0 (a discarded write), x1=0, x2=128, stores x1 at
128, initializes x3=1, reloads x3 from 128, takes `beq x3,x1,+8`, skips the
wrong-path write to x5, sets x4=x3+1, then executes `ecall`. With the
sequential simulator's default `mtvec=0`, this final ECALL halts. Expected
architectural outcomes for assertions are x0=0, x1=0, x2=128, x3=0, x4=1,
x5=0, and RAM[128]=0.

## Adapter package and API boundary

Keep the bridge in the standalone TypeScript package
`code/packages/typescript/riscv-core-adapter`, depending on `core`,
`riscv-simulator`, and the existing CPU simulator types as required. Do not
make `core` depend on the ISA package and do not modify either generic engine
to accommodate this adapter. The bridge is a typed `ISADecoder` with
`forwardingMode: "operand-indexed-v1"`.

In Decode, call the real `RiscVDecoder.decode(rawInstruction, pc)` and map its
`DecodeResult` fields into a `PipelineToken`: mnemonic, source and destination
registers, immediate, `regWrite`, `memRead`, `memWrite`, and `isBranch`.
`rs1` and `rs2` identities must match the decoded source positions. RISC-V x0
uses the Core's zero-register configuration. Unknown and unsupported
instructions must fail clearly in this narrow adapter instead of silently
acting as NOPs. Because the repository decoder currently labels several
privileged SYSTEM encodings as `ecall`, this profile additionally accepts only
the exact zero-vector encoding `0x00000073` for termination.

In Execute, use the real `RiscVExecutor.execute` for the supported arithmetic
and branch operations. Build an isolated scratch register file from the Core
register snapshot and overlay the token's `forwardedOperands` for their named
source registers before invoking it. This lets the real executor consume the
EX/MEM values selected by HOS07a without allowing its immediate register
writes to affect architectural Core state. Translate its destination result
to `writeData`; the Core's existing WB callback is the only architectural
register commit. A write to x0 remains discarded.

The existing executor directly mutates the `Memory` object passed to stores,
and computes loads by reading it during Execute. Never pass Core RAM to that
executor. For `sw`, give it isolated scratch memory, use the executor's
result to confirm the store bytes/address, and let the existing Core MEM
callback perform the only architectural store. For `lw`, do not invoke the
executor's early memory read: use the actual decoded base and immediate to
place the effective address in `aluResult`, and let Core MEM supply the
loaded value to WB. The adapter handles only aligned word
loads/stores in bounded RAM; byte/halfword, unaligned, MMIO, and faulting
accesses are out of scope.

For `beq`, derive `branchTaken` and the actual next address from the real
executor's `ExecuteResult.nextPc` (`pc + 4` when not taken, target when
taken). Set `branchTarget` to that actual next address. This fixture uses the
existing Core's static not-taken prediction and its control-hazard flush.
Do not add a second branch predictor or manually redirect the Core from the
test harness.

For the final ECALL, attach the existing `RiscVExecutor` to a default
`CSRFile`. Its current `mtvec=0` result is `halted=true`; map that result to
the token's `isHalt` so the Core stops when it reaches WB. This reproduces
only the existing sequential simulator's zero-vector termination behavior.
It is not a trap, privilege, interrupt, or OS syscall implementation.

## Execution and comparison contract

The fixture adapter outside the package may read `input.json` and construct
two isolated machines:

1. A Core with 32 32-bit registers, x0 hardwired to zero, 256-byte RAM, entry
   PC 0, and the exact initial word and program bytes.
2. An independent `RiscVSimulator(256)` loaded with the same bytes and initial
   memory, run through its public sequential API until ECALL or the bounded
   instruction budget.

The Core must run through its native `step()` / `run()` path. The verifier
must observe actual IF/ID/EX/MEM/WB tokens, a real load-use stall and MEM
forward, an actual taken-branch flush, and WB-committed registers. It must
not synthesize stage traces or cycle counts from fixture fields. Compare
both engines' final x0–x31 state, the touched RAM word, and the ordered
architectural instruction PC path. Also assert that x5 remains zero and that
the wrong-path instruction at PC 28 never reaches WB.

The Go expected pipeline trace is a separate reference. Its source-stage
timing and per-cycle snapshots are not a TypeScript oracle. Compare the
architectural PC path and final registers/RAM, and separately report TS
cycle counts, stall/flush totals, and WB timing. Exact per-cycle parity is
not required or implied. Any deliberate final-state mismatch must fail the
native comparison and identify the differing PC/register/memory address.

## Phase-one limits and evidence

- No full RV32I coverage claim, privileged trap handler, CSR retirement,
  interrupts, MMIO, unaligned access, precise exception, rollback, board, or
  OS boot.
- No changes to `RiscVDecoder`, `RiscVExecutor`, generic `Core`, HOS07a's
  scalar compatibility path, browser modes, or Go.
- Store effects occur in Core MEM and register effects in Core WB. The
  sequential simulator applies those effects in its single instruction
  execution step; compare architectural end state and instruction path, not
  intermediate memory timing.
- The fixture and input-only test adapter remain outside the publishable
  package. The package can keep an empty host-capability manifest.
- Build evidence must run both the new package BUILD and affected `core`,
  `riscv-simulator`, and `cpu-simulator` package gates with their pinned
  toolchain. The external verifier compares the exact input SHA above and
  runs actual engines before consulting the Go expected trace.

## Acceptance tests for implementation

1. Independently call the public sequential `RiscVSimulator` with the exact
   fixture bytes and establish the documented result before testing the Core.
2. Run the staged adapter with the same bytes and initial memory. Observe a
   real two-source store operand handoff, the load-use hold/release, the taken
   branch flush, correct WB results, and no wrong-path x5 write.
3. Assert the final 32-register image and RAM[128] match the independent
   sequential run and the explicit architectural outcomes above.
4. Assert every retired WB token's PC and raw word agrees with the sequential
   executed path, and that every native IF word matches the Core's RAM at
   that address. Wrong-path fetches may appear in IF, but the skipped PC 28
   must not retire to WB.
5. Check the external adapter/package boundary does not add filesystem,
   process, or environment capabilities to package source.
