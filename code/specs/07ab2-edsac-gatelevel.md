# Spec 07ab2 — EDSAC Gate-Level Simulator

**Architecture:** Cambridge EDSAC (1949 order code)

**Rust package:** `edsac-gatelevel`

**Behavioral oracle:** `edsac-simulator`

**Gate dependencies:** `logic-gates`, `arithmetic`

## Purpose and fidelity boundary

This package is the digital-logic partner for Spec 07ab. It implements the
complete checked EDSAC order-code surface with repository Boolean gates,
ripple-carry arithmetic, and master/slave D flip-flops. It models the stable
instruction-boundary state of the 1949 machine; mercury delay-line propagation,
valve analogue behavior, Initial Orders assembly, and wall-clock timing remain
outside this layer.

Host control may sequence clock edges, own unbounded paper-tape and teleprinter
buffers, retain traces, and validate installed-program metadata. It must not
calculate an architectural Boolean, arithmetic, shift, branch, address, memory,
or sequence-control result.

## Persistent topology

Only fixed-width machine state is counted as flip-flops. The input tape,
teleprinter transcript, their host cursors, and installed origin/length are
peripheral or lifecycle metadata, but are still included in complete snapshots
and transactional rollback.

Bounded execution retains at most 65,536 traces and per-step output events.
Larger caller limits are rejected before any clock edge; trace storage is
fallibly reserved so allocation pressure also becomes a typed atomic error.

| Component | Flip-flops |
|---|---:|
| 512 even 18-bit store locations | 9,216 |
| 512 odd 17-bit store locations | 8,704 |
| 10-bit sequence control register | 10 |
| 17-bit order tank | 17 |
| 71-bit accumulator | 71 |
| 35-bit multiplier | 35 |
| 35-bit multiplicand | 35 |
| Multiplicand-length latch | 1 |
| Five-bit last-output register | 5 |
| Halt latch | 1 |
| **Total** | **18,095** |

The public `FLIP_FLOP_COUNT` constant and `flip_flop_count()` method report
that exact total. Public register snapshots retain Spec 07ab's 15-bit tank
slices; the accumulator's low four padding bits and each 35-bit operand's low
ten padding bits are hard-wired zero and do not create fictitious storage.

`gate_count()` is a stable educational estimate: six primitive gates per DFF
plus 36,000 combinational gates for order decoding, store selection, tank
routing, serial arithmetic, product/collate networks, shifts, I/O selection,
branching, and clock control. It is neither a valve count nor a physical die
or delay-line model.

## Combinational and sequential paths

- Five opcode wires feed a NOT/AND decoder with one line for every implemented
  order. Invalid or short-only/long mismatches are rejected before a rising
  edge.
- Ten address wires select the short store through a gate-built equality and
  multiplexer network. Writes drive every location through the corresponding
  one-hot select/mux line. Long operands clear the low address wire through an
  AND gate and select the adjacent even/odd pair.
- Repository full adders form 15-bit ripple chains for accumulator addition,
  rounding, collation, sequence-control movement, and product accumulation.
- Negation, sign tests, E/G branch selection, I/O field replacement, T/U store
  selection, and halt are Boolean-gate networks.
- R/L orders are explicit 71-wire permutations repeated for the decoded
  pulse count. The multiplier network is built from AND partial products and
  ripple-carry reductions; host multiplication is not an architectural path.
- Every fixed-width persistent update clocks through repository D flip-flops.
  Host buffers and lifecycle metadata commit at the same instruction boundary.

## Lifecycle, traces, and differential acceptance

The public checked lifecycle mirrors Spec 07ab: clear construction and reset,
strict little-endian transport, checked cell and long-word access, complete
owned state/restore, paper-tape input, atomic `step`, transactional `run`, and
transactional `execute`/`execute_words`. Errors and successful traces use the
functional package's public types so callers can compare machines directly.

Tests lock the gate machine against `edsac-simulator` for every order family,
both legal operand lengths, short/long store packing, signed branches, serial
shifts, multiplication, collation, rounding, paper-tape and teleprinter I/O,
halt, complete snapshots, and every typed lifecycle/decode failure. Faults
must leave all DFFs and host metadata unchanged.

A transactional run fault after speculative input, memory writes, or output
restores the complete state at the start of that call. A failed step keeps the
current order available to retry and preserves side effects from earlier
successful steps. Invalid transport, tape replacement, and snapshot restore
leave the entire current state intact.

One terminal-output overflow schedule proves these are distinct public
rollback boundaries. Install short orders O 101 (`0x90ca`), I 100 (`0x80c8`),
and O 102 (`0x90cc`) at sequence locations 1021–1023; provide tape byte
`0x15`; and seed cells 100–102 with `0x00100`, `0x1b000`, and `0x0e000`.
The last O first prepares output code `0x0e`, then reports
`SequenceControlOverflow` because its sequential successor is outside the
store. From a fresh full image, `run(3)` rolls back both successful-prefix
effects and the failed O, including tape consumption, cell 100, and output.
From a second fresh image, two successful `step()` calls commit O 101 and I
100; the failed final `step()` leaves that prefix intact, including exactly one
output code `0x1b`, last-output `0x1b`, input cursor 1, and cell 100 `0x00115`.
Neither failed boundary publishes the terminal O's `0x0e`.

Patch only cell 1023 to Z 0 (`0xd000`) in both schedules. Retrying with `run(3)`
for the first and `run(1)` for the second must halt with the same complete
literal frame and the same three successful traces: O 101, I 100, and Z 0.
The regression compares both `EdsacSimulator` and `EdsacGateLevel` with
independent literal frames and trace values. A negative control that changes
only `last_output` to `0x0e` must be rejected at that field. This is a finite
software sequence-control fault and recovery check, not a hardware claim.

A deterministic recovery scenario uses a small synthetic input/output program.
It tries malformed inputs at instruction boundaries, exhausts a run budget
after speculative tape and teleprinter effects, and retries a tape read after
input exhaustion. Check exact errors, complete machine frames, and independent
expected tape codes. The plan exercises the public machine boundary in process.

A seeded restart schedule begins at a saved checkpoint after the first input
and output orders. It generates a bounded order for two distinct faults: an
invalid saved input cursor and an exhausted run budget. Each operation must
return its typed error without changing any field in the complete saved frame.
After the fault schedule, the test advances through the next read and output
orders to create a state that differs from the checkpoint, including an extra
output. It asserts the divergence, restores the exact saved checkpoint in both
models, and asserts the full frame has rolled back before replay. A no-op
restore therefore fails before replay can conceal stale state. The test then
replays the remaining orders. The seed, generated order, checkpoint, and replay
command must be visible in failure diagnostics. The final state is checked against
literal expected I/O and memory values as well as the independent functional
model. This is a finite deterministic software schedule; it does not claim
physical hardware or arbitrary host-adapter fault coverage.

Debug and release tests, Clippy and rustdoc with warnings denied, the package
BUILD recipe, and at least 80% line coverage must pass.
