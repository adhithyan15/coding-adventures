# 07d2 — Intel 4004 Gate-Level Simulator

## Scope

The Rust `intel4004-gatelevel` package is the gate-backed partner of the
functional `intel4004-simulator` defined by Spec 07d. Both implement the same
46-instruction Intel 4004 surface plus the repository's `HLT` test opcode.

This is an educational ISA-level gate model, not a transistor-accurate die or
cycle-accurate reconstruction. Host values may control dispatch, ROM addressing,
and trace construction. Architectural arithmetic, logic, decode, PC increments,
selector formation, and persistent state must use the repository's Rust gate,
adder, and sequential primitives.

## Required ISA surface

The gate simulator implements every encoding accepted by the functional oracle:

- machine control: `NOP`, repository `HLT`;
- register and immediate: `LDM`, `LD`, `XCH`, `INC`;
- arithmetic and carry: `ADD`, `SUB`, `CLB`, `CLC`, `IAC`, `CMC`, `CMA`,
  `RAL`, `RAR`, `TCC`, `DAC`, `TCS`, `STC`, `DAA`, `KBP`;
- control: `JCN`, `JUN`, `JMS`, `ISZ`, `BBL`;
- register-pair and indirect: `FIM`, `SRC`, `FIN`, `JIN`;
- RAM and ports: `WRM`, `WMP`, `WRR`, `WPM`, `WR0`–`WR3`, `SBM`, `RDM`,
  `RDR`, `ADM`, `RD0`–`RD3`;
- bank selection: `DCL`.

`FIN` and `JIN` form their page from the address of the next instruction byte
(the PC has already advanced), so at `0x0FF` they use page `0x1xx`, and `0xFFF`
wraps to page 0. This is identical to Spec 07d and published 4004 behaviour
(ING04 F1, corrected in slice O3; earlier revisions used the page of the `FIN`
or `JIN` byte itself). `JCN` and `ISZ` use the next page as well.

The arithmetic, BCD, page-relative target, three-level circular stack, RAM,
status, port, and selector semantics are identical to Spec 07d.

## Gate provenance

### Combinational paths

- The 8-bit instruction decoder recognizes families with AND/OR/NOT networks.
- The 4-bit ALU uses the `arithmetic` crate's gate-backed ALU for add,
  complement, increment, decrement, AND, and OR.
- Subtraction is complement-add through the same ALU.
- PC increments traverse a 12-stage half-adder chain.
- JCN and ISZ predicates reduce accumulator/register bits with gate trees.
- DCL and SRC selector masks pass through the gate ALU.

### Persistent state

All mutable architectural state is stored in D flip-flops. Read-only program
ROM is external and excluded from the count.

| State | D flip-flops |
|---|---:|
| R0–R15 | 64 |
| Accumulator and carry | 5 |
| Program counter | 12 |
| Three return registers and stack pointer | 38 |
| RAM main characters | 1,024 |
| RAM status characters | 256 |
| RAM output ports | 16 |
| RAM bank/register/character selectors | 8 |
| ROM port | 4 |
| Halt state | 1 |
| **Exact total** | **1,428** |

`FLIP_FLOP_COUNT` is the public exact topology constant. `gate_count()` remains
an educational estimate of gates in storage and combinational paths and must be
larger than six gates per persistent flip-flop.

### HALT storage authority

The one-bit HALT `StateRegister` Q output is the sole architectural halt
authority. Observation, snapshots, reset, program load, checked restore,
instruction-step and bounded-run guards, `HLT` execution, and transactional
rollback must read or clock that Q bit. A private host Boolean may remain only
as a synchronized diagnostic observer. Deliberately corrupting that observer
in either direction must not change execution, faults, returned snapshots, or
run results, and the next simulator-owned transition must repair it from Q.

No lifecycle or execution path may write the HALT storage outside one reviewed
clock helper. That helper must call the shared two-phase `StateRegister::write`
path and then synchronize any observer from Q. The exact topology inventory
must be derived independently from the lengths of the owned register, PC,
stack, RAM, selector, port, and HALT storage containers and must total 1,428
D flip-flops.

Structural conformance tests lock the complete HALT transition chain and reject
compile-valid hostile variants that make the observer decisive, hide that
bypass behind a helper, retain a dead clock anchor, overwrite a clocked `HLT`,
or assign the underlying DFF state directly. Every hostile variant must first
type-check as an isolated full crate before validator rejection.

## Checked public contract

```rust
impl Intel4004GateLevel {
    pub fn new() -> Self;
    pub fn reset(&mut self);
    pub fn load_program(&mut self, program: &[u8])
        -> Result<(), Intel4004Error>;
    pub fn restore(&mut self, state: &GateState)
        -> Result<(), Intel4004Error>;
    pub fn step(&mut self) -> Result<GateTrace, Intel4004Error>;
    pub fn run(&mut self, program: &[u8], max_steps: usize)
        -> Result<Vec<GateTrace>, Intel4004Error>;
    pub fn snapshot(&self) -> GateState;
}
```

The gate package shares `Intel4004Error` with the functional package. It rejects
oversized ROM images, illegal encodings, truncated two-byte instructions, and
steps after halt. Rejected loads and steps leave the complete snapshot unchanged.
`restore` validates the complete owned state before changing the machine. `run`
grows its trace only as instructions are accepted, must not allocate from an
untrusted `max_steps` value, and restores the caller's complete pre-run state
after any late execution fault.

`GateState` owns the full ROM, registers, PC, stack and pointer, RAM and status,
ports, selectors, carry, accumulator, and halt state. Callers cannot mutate the
machine through a snapshot.

## Acceptance tests

Completion requires:

1. Component tests for gate conversion, ALU, decoder, registers, PC, stack, RAM,
   and ports.
2. Full-state and trace differential execution against `intel4004-simulator`
   for every specified first-byte encoding.
3. Differential workloads covering RAM/status/ports, BCD and arithmetic,
   taken/fall-through page branches, indirect fetch/jump (including `FIN`,
   `JIN`, `JCN`, `ISZ` at `xFE`/`xFF` page ends), and circular stack.
4. Atomic oversized-load, illegal-opcode, truncated-fetch, halted-step, and
   unbounded-limit boundaries.
5. Reset/snapshot/restore determinism, transactional run rollback, deliberate
   two-way HALT-observer divergence, and the exact container-derived
   1,428-DFF topology.
6. Exact source-chain locks plus five compiler-checked hostile full-crate
   observer, helper, dead-anchor, post-commit, and direct-Q variants.
7. A working BUILD recipe, workspace membership, format, warnings-denied Clippy
   and rustdoc, and at least 80% core line coverage with a 95% target.

## Completion audit

Complete locally. HALT Q is authoritative through the entire lifecycle and the
private observer is proven non-decisive under deliberate divergence in both
directions. Checked restore validates the complete snapshot before mutation,
and a late `run` fault restores the caller's complete pre-run state, including
HALT Q. Independently derived owned-container counts total exactly 1,428 DFFs.

The differential now covers all 256 first-byte classifications: 240 valid
transitions and 16 matching typed atomic unknown-opcode faults. The package has
90 component/unit tests, seven integration tests, and four doctests. All five
hostile full-crate variants type-check before the structural validator rejects
their observer, helper, dead-anchor, post-commit, or direct-Q bypass. Format,
warnings-denied Clippy and rustdoc, release tests, the affected build, and
96.69% package-source line coverage (1,607/1,662) are green.
