# HOS07b1 — Browser view of live RV32I Core cycles

**Status:** specification only. This is an optional browser view over the
bounded HOS07b staged adapter. It adds no CPU, adapter, fixture, or browser
runtime implementation.

## Goal

Expose the existing TypeScript five-stage `Core` in the browser workbench so a
learner can advance the real pipeline by cycle and inspect stage snapshots.
The current board-backed, instruction-at-a-time CPU mode remains the default
and keeps its current controls and behavior. Unix file-read and semantic OS
profile sessions remain separately stateful and independent.

This view demonstrates the repository's bounded staged RV32I adapter. It does
not claim historical pipeline fidelity, full RV32I coverage, Go cycle parity,
or equivalence to a specific physical CPU implementation.

## Existing bounded program and adapter

Use only the HOS07b adapter package at
`code/packages/typescript/riscv-core-adapter` and its existing external
verifier at
`code/specs/fixtures/go-riscv-d05-v1/test-adapters/typescript/adapter.test.ts`.
The demo input is the existing
`code/specs/fixtures/go-riscv-d05-v1/input.json`, SHA-256
`fcf69bf2c614f0119c10c2b5d8a1b742c2bf9c1e7d847650ee6c09e736930744`, with
case ID `dependent-store-load-branch`. Its 256-byte RAM, 100-cycle bound,
program bytes, and initial memory word are consumed as data. The browser uses
the program bytes and initial memory only; it never loads the Go expected
pipeline trace as an execution input or a source of displayed frames.

Construct a fresh `Core` with the same bounded configuration established by
the HOS07b verifier: 32 32-bit registers, x0 hardwired to zero, 256 bytes of
RAM, entry PC 0, and the initial word at byte address 128. Install a
`RiscVCoreAdapter` with the program length and RAM size. Reuse its real
`RiscVDecoder` and `RiscVExecutor` integration. Do not add browser-side
instruction decode, an independent cycle scheduler, or a playback array.

The fixture input is an explicit build and test dependency because it supplies
the live demo bytes. The separate `trace.json` remains a reference artifact
only and is not bundled or read by the browser view. Keep the fixture bytes
and initial state aligned with the HOS07b external verifier; do not copy the
expected cycle trace into application source.

## Workbench interaction

Add an execution-mode control inside the existing CPU view:

- **Board instruction mode** remains selected initially and preserves the
  existing board selector, instruction Step/Run/Reset, register display,
  instruction history, and device effects.
- **Live Core cycle mode** owns a separate Core instance. Selecting it does
  not advance or reset the board instance. Switching modes preserves each
  mode's current state until its own Reset control is used.
- Unix commands, descriptor state, and syscall controls remain independent
  from both CPU modes. OS profile stimuli, tick, events, and Reset also remain
  independent.

In Live Core cycle mode, **Step** calls `Core.step()` exactly once and renders
that call's returned snapshot. **Run** repeatedly calls the same live step
method until the Core halts or the fixture's 100-cycle limit is reached.
Run must not construct a separate fast-forward result or use the expected
trace. **Reset** constructs a fresh adapter/Core pair from the same input and
clears only the live-cycle view's counters and snapshots. At the cycle limit,
show an explicit bounded/stopped status; do not imply the Core halted if it did
not.

The live panel shows:

- cumulative Core cycle count, bounded-run status, and `PipelineSnapshot.pc`
  labeled as the **next fetch PC**. It is not the retired instruction PC or an
  architectural PC. Show a retired PC only from a non-bubble WB token; its PC
  identifies the instruction retiring in that cycle.
- the actual IF, ID, EX, MEM, and WB tokens from the latest Core snapshot,
  including PC and decoded mnemonic when present;
- bubble, stall, flush, and any synthetic terminal placeholder distinctly,
  without presenting a marker as a fetched guest instruction;
- actual non-bubble WB retirement observations in order, with PC and
  instruction identity available from the token;
- the Core-reported stall and flush totals, plus operand-indexed bypass records
  with their source stages when present;
- final register values and the touched RAM word after completion.

Empty stages and synthetic markers are labeled as such. The display must not
infer a retirement, bypass, stall, or flush from a fixture cycle number. Use
text nodes for guest-derived labels and values. Every selector, button, stage
slot, status, and counter has an accessible name or semantic role; controls
remain keyboard operable.

Keep control-flow observations separate: a changed next-fetch PC reports where
the pipeline will fetch next, while `flushing` reports the Core's explicit
flush event for that snapshot. Neither value by itself implies that a
particular instruction retired; retirement is derived from the snapshot's WB
token.

## Expected bounded outcome

The program contains real `addi`, `sw`, `lw`, `beq`, and exact zero-vector
`ecall` words accepted by HOS07b. The live view must expose the actual
load-use hold/release, operand forwarding, taken branch redirect/flush, MEM
store/load, and WB register commits produced by `Core.step()`.

After the Core halts, architectural state must match the independent
instruction-at-a-time simulator result in HOS07b: x0=0, x1=0, x2=128, x3=0,
x4=1, x5=0, and RAM[128]=0. The wrong-path instruction at PC 28 must not
retire. Show the TypeScript Core's own cycle count and event counts; do not
assert or display Go's per-cycle trace as if it were this Core's timing oracle.

## Acceptance tests for the later implementation

1. Preserve existing DOM coverage for the default board instruction mode,
   Unix session, and both semantic OS profiles.
2. Select Live Core cycle mode, press Step once, and verify exactly one real
   Core cycle is shown while board, Unix, and OS-profile state remain
   unchanged.
3. Press Run and verify actual staged execution reaches halt within the fixture
   budget, with observed stall, flush, bypass, and retirement evidence from
   Core snapshots.
4. Verify the final register image and RAM word above; the wrong-path PC 28
   does not retire.
5. Reset and rerun. The sequence of live Core snapshots and final state are
   deterministic, and reset does not alter board instruction state or Unix/OS
   sessions.
6. Confirm the browser runtime imports only the fixture input data, never the
   expected Go trace, and the adapter library adds no filesystem, process, or
   environment capability.

The future browser package BUILD must install the adapter and its actual
transitive TypeScript dependencies in leaf-to-root order. Repository input
routing must name the exact input fixture and the browser consumer; it must
not make the expected Go trace an input to the TypeScript browser package.
Validate with the repository-pinned Node 22.23.5/npm 11.13.0 toolchain and
DOM tests. Windows BUILD behavior is reviewed separately when no Windows
runner is available.
