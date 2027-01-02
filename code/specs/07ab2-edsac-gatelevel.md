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
  selection, and halt are Boolean-gate networks. F replaces only bits
  12–16 of its short destination; the other selected store bits hold,
  including sandwich bit 17 at an even destination.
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
The O-then-F sequence also covers every five-bit output code at even
set/clear and odd destinations. Its 96 paired cases compare complete frames
and traces to an independent oracle and reject a dropped sandwich bit or a
wrong emitted code.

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

A reset-after-fault schedule exercises the lifecycle boundary after committed
host-visible I/O. Reuse the terminal fixture's public O 101 (`0x90ca`) and I
100 (`0x80c8`) orders at 1021 and 1022, then require
`SequenceControlOverflow` from `step()` at 1023. The preserved committed frame
is memory[100]=`0x00115`, SCR 1023, input cursor 1, output `[0x1b]`,
last-output `0x1b`, order tank `0x80c8`, multiplicand `[0x0040, 0, 0]`, and
loaded extent 1021/3. Check this same typed error and complete frame on both
the functional and gate simulators.

Call public `reset()` on each simulator and compare every field with an
independently constructed power-on frame: zero memory and registers, SCR zero,
short multiplicand length, empty tape and output, input cursor zero,
last-output zero, not halted, and loaded extent 0/0. Load the new literal
three-word image `[0x80c8, 0x90ca, 0xd000]` at origin zero, set tape `[0x07]`,
and seed memory[101]=`0x0e000`. Running exactly three orders must produce
literal traces `(0→1, 0x80c8, I 100F, 0x07)`,
`(1→2, 0x90ca, O 101F, 0x0e)`, and `(2→3, 0xd000, Z 0F, no I/O)` on both
implementations. Independently construct the full final frame: only those
three program words, memory[100]=7, memory[101]=`0x0e000`, SCR 3, order tank
`0xd000`, zero accumulator/multiplier, multiplicand `[0x2032, 0, 0]` with
short length, tape `[0x07]` at cursor 1, output `[0x0e]`, last-output `0x0e`,
halted, and loaded extent 0/3. This exact state demonstrates that neither the
old tape cursor nor old output prefix survives reset. A negative control that
adds stale output `0x1b` to the independent final frame must be rejected at
the `output` field. This is another finite in-process recovery test and does
not add production hooks or claim physical I/O behavior.

A terminal-input schedule checks input exhaustion, transactional run rollback,
committed step boundaries, and refill behavior on both public simulators. Cross
all 32 tape codes `c` in 0–31 with `(address, base)` values `(100, 0x34560)`,
`(100, 0x14560)`, and `(101, 0x14560)`, for 96 cases. The initial destination
word is `base + (31 - c)`. Restore a complete literal frame at SCR 1022 with a
two-word loaded extent: both memory[1022] and memory[1023] hold the short I
order `0x8000 + 2*address`, the tape is `[c]` at cursor zero, and destination
memory contains that initial word. Seed all memory cells and the nonzero
register and peripheral fields with legal sentinels; set the cursor to zero,
halted to false, and the loaded extent to 1022/2. The independent frame
constructor records every field exactly.

First call `run(2)`. The first I can consume the only tape code, but the second
I exhausts the tape. The run must return `InputExhausted` and roll back to the
entire entry frame. From that reinstated entry frame, one direct `step()` must
succeed with the
literal trace `1022 → 1023`, raw I order, address, short length, mnemonic `I`,
description `I <address>F`, and I/O code `c`. Its full post-frame has
memory[address] equal to `base + c`, cursor one, SCR 1023, and the fetched raw
order in the order tank. The multiplicand is the low 17 bits of the pre-write
destination word shifted left 28 and packed into three big-endian 15-bit
digits; all other fields are preserved.

Calling `step()` again before refill must return `InputExhausted` with the full
committed frame unchanged. `set_input([31 - c])` must change only the tape and
rewind its cursor. A final `step()` at SCR 1023 has available input but cannot
retire because advancing sequence control would overflow. It must return
`SequenceControlOverflow` and leave the complete post-refill frame unchanged,
including its input cursor and destination word. Since the refill code differs
from `c` in every case, the negative control for a leaked refill write is
discriminating.

Use the same full-frame/result comparator for the 96 paired cases and named
wrong-frame controls: a consumed cursor after a failed terminal I, a leaked
destination write after run rollback, a leaked refill write after terminal
overflow, reporting sequence overflow instead of input exhaustion when the
terminal I has no tape byte, and a dropped even-cell sandwich bit at address
100. Mutate one field at a time so each control localizes its own fault. The
refill code differs from `c` in every
case, so a terminal write leak is visible in the destination cell. Report
counts per engine: 96 successful first steps, 96 `run(2)` input-exhaustion
errors, 96 direct-step input-exhaustion errors, and 96 terminal sequence
overflows. These are finite lifecycle and rollback checks in the public
software simulators, not claims about paper-tape hardware.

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

## Paired full-step T/U store frames

Add a bounded acceptance test for the T and U store orders in both the
functional and gate-level simulators. Cross opcode T/U, F/D length, encoded
addresses 0, 1, 510, 511, 1022, and 1023, and four unsigned 71-bit
accumulator values: 1, 2^53, 2^70 + 2^36 + 1, and 2^71 - 1. This is exactly
96 paired cases (24 for each opcode/length pair), each restoring a literal
full frame with a two-word loaded extent at origin 17 and stepping once.
Place each literal raw order `4096*opcode +
2*address + length_bit` at memory[17]. Fill all 1024 memory cells with
distinct legal sentinels before replacing memory[17] with that order. Seed
nonzero multiplier and order tank, a padded multiplicand, the opposite old
multiplicand length, a partially consumed input tape, and output with a
matching last-output value.

The independent oracle must construct the complete expected initial and
post-step `EdsacState` frames from literals, not by calling an instruction
encoder or by treating simulator agreement as the expected result. Represent
the accumulator as five big-endian 15-bit digits of `A << 4`. The operand
loaded before a store is derived from the old memory: F/short uses the
addressed cell's low 17 bits shifted left 18; D/long reads the aligned even
cell as junior and its odd neighbor as senior, then forms `(senior << 18) +
junior`. The shared numeric value is shifted left 10 to form the expected
three-digit multiplicand with the instruction's new length. T clears all five
accumulator digits after storing; U preserves all five.

F writes the high 17 bits of A (`A >> 54`) to the entire addressed cell,
including clearing the even cell's former bit 17. D writes the low 18 bits
of `A >> 36` to the aligned even/junior cell and `A >> 54` to its odd/senior
neighbor, including when the encoded address is odd. The full expected frame
must account for all memory cells and registers, SCR 18, the raw order tank,
halted state, loaded extent, input and cursor, output, and last-output. Check
all nine trace fields literally: PC 17 to 18, raw order, opcode, encoded
address, length, mnemonic, description (for example `U 1023D`), and no I/O.

Include three independent negative controls with named case diagnostics. For
U 1023D with A=2^53, the correct even/odd pair is `(0x20000, 0)`; retaining
the prior even value must be rejected specifically at memory[1022], even
when both implementations agree and traces are correct. Replacing the
pre-write multiplicand with one derived from post-write memory must fail at
`multiplicand`. Clearing U's discarded low accumulator tail for A=1 must fail
at `accumulator`. These controls establish oracle sensitivity, not additional
simulator features. The matrix is exhaustive only for the stated cross
product and one-step state contract; it makes no claim about arbitrary
programs or physical hardware.

## One-step Y round frames (synthetic differential evidence)

Add a bounded paired test for the Y rounding order using only the two public
machine APIs. This is a one-step state-transition check, not a hardware claim
or an exhaustive program proof. Restore a literal loaded frame with SCR 17,
loaded extent two words, and `Y 100F` (`0x60c8`) or `Y 101F` (`0x60ca`) at
memory[17]. Seed memory[100] with `0x20003` and memory[101] with `0x10002`.

Cross six high and six low values for each instruction (72 cases total):

- `H = {0, 31, 2^20-1, 2^34-1, 2^34, 2^35-1}`;
- `L = {0, 1, 2^35-1, 2^35, 2^35+1, 2^36-1}`;
- pre-state accumulator `A = H * 2^36 + L`.

Pack the 71-bit accumulator as five 15-bit digits holding `A << 4`. The
independent oracle computes `A' = (A + 2^35) mod 2^71`; bits 0 through 34 are
preserved. Expected multiplicand is `[0, 0x6000, 0]` for address 100 and
`[0x4000, 0x4000, 0]` for address 101, derived independently from a pre-step
read of the addressed short cell. The accumulator, multiplicand and its length,
SCR, and order tank change. The complete post-state must preserve all memory,
multiplier, input and cursor, output, last output, halted flag, `loaded_origin`,
and `loaded_words`. Both models start from the same restored full frame and
must match the literal oracle after one step.

Check every public trace field literally: PC 17 to 18, instruction word,
`Opcode::Y`, encoded address, `Length::Short`, mnemonic `Y`, description `Y
100F` or `Y 101F`, and `io_code: None`. Three mutants must pass through the same
first-difference comparator: omit carry from `(H=31,L=2^35)`, lose the low bit
for `(H=0,L=1)`, and retain the pre-step multiplicand for an odd case. Each
must identify the expected state field and replay case. No production change
is in scope unless this independent suite finds a real mismatch and that
finding is separately discussed.

## One-step C collate frames (synthetic differential evidence)

Add a paired one-step acceptance test for C collation using the two public
simulators. Restore a complete frame with SCR 17 and a two-word loaded extent.
Fill memory with distinct legal parity-appropriate sentinels, then set
memory[100] to `0x20001`, memory[101] to `0x10002`, and memory[17] to the
literal raw C order `30*4096 + 2*address + length_bit`. Cross addresses 100
and 101, short and long lengths, and multiplier values
`H ∈ {0, 1, 2^17, 2^35-1}` for 16 cases per simulator. Set the 71-bit
pre-state accumulator to `A = 2^71-1` in five 15-bit digits of `A << 4`;
represent H as three big-endian 15-bit digits of `H << 10`. Seed a nonzero
order tank, a padded nonzero multiplicand with the opposite length, a
partially consumed input tape, output and matching last-output, a clear halt
flag, and the two-word loaded extent at 17.

Construct the literal multiplicand `R` independently from the seeded memory:
short address `i` uses `(memory[i] & 0x1ffff) << 18`; long address `i` uses
`(memory[(i & !1) + 1] << 18) + memory[i & !1]`, so both encoded long addresses
read the same even/junior and odd/senior pair. Represent each 35-bit `H` and
`R` as three big-endian 15-bit digits of its value shifted left ten. The
independent expected accumulator is
`(A + ((H & R) * 2^36)) mod 2^71`. Its low 36 bits stay all ones. Across the
matrix, eight accumulators change and eight do not for each simulator.

The full expected frame changes only accumulator, multiplicand and its new
length, SCR 18, and the raw order tank. Every memory cell, multiplier, input
and cursor, output, last output, halted flag, and loaded extent remains equal
to the literal entry frame. Check all trace fields: PC 17 to 18, raw order,
`Opcode::C`, encoded address, length, mnemonic C, description `C 100F`,
`C 101F`, `C 100D`, or `C 101D`, and no I/O code.

Pass two wrong-accumulator controls through the same first-difference oracle.
For address 100, long, and `H=1`, a missed lower-to-upper carry leaves the
correct third accumulator digit `0x03ff` but keeps the first two at
`0x7fff, 0x7fff` instead of zero. For address 100, long, and `H=2^17`,
omitting even-cell sandwich bit 17 from R leaves the original all-one
accumulator instead of the independently expected `2^53-1`. Each control
changes only accumulator and must localize there. This is a finite software
one-step conformance check, not a physical hardware claim.

## Direct long-word accessor frames

Exercise the public `read_long` and `write_long` APIs in both simulator
engines independently of instruction decoding. For each even address `2*k`,
`k=0..511`, define `junior=(1-(k mod 2))*131072+k+1`, `senior=65536+k`,
and `W=senior*262144+junior`. Seed the even cell's bit 17 opposite the bit 17
requested by `junior`, while preserving other legal sentinel bits. The complete
literal input frame has distinct legal memory sentinels, nonzero registers and
peripherals, and an explicit loaded extent. After writing W, the independent
frame oracle expects only the aligned pair to become `memory[2*k]=junior` and
`memory[2*k+1]=senior`; reading the even address returns exactly W.

For odd addresses 1 through 1021, reading and zero-writing must return
`MisalignedLongAddress` and preserve the entire committed frame. At address
1023, both APIs report `InvalidAddress` because the bounds check precedes
parity. Each engine and each public API therefore
has 512 successful even accesses, 511 in-range odd alignment errors, and
terminal address errors. This direct API contract is separate from instruction
`1023D`, whose decoder folds the encoded address to the even/odd pair.

Use the same full-frame comparator for two isolated controls: a typed rejection
with a leaked zero into the even neighbor, and a write that omits requested bit
17. The matrix is finite accessor conformance, not a physical-hardware claim.
