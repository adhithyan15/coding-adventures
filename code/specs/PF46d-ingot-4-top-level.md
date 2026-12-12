# PF46d - Ingot-4 top level: wiring the six blocks into a CPU

**Status:** Draft, written with the implementation (issue #20797, work item
PF-046d).
**Parent:** PF46 (the chip spec; it still says "Nibble-4" in places, and
`Ingot-4` is the same chip under its family name).
**Relationship to PF46:** PF46 is in an open PR, so this file does **not**
rewrite any PF46 text.  It is the *top-level design section* PF46 section 15
item PF-046d asks for: everything PF46 leaves open about how the six blocks
become one machine.  Where PF46 already decides something (section 5 reset
state, section 6.1 byte-per-clock fetch, section 7.3 pin map, section 7.4 peek,
section 10 golden corpus) this file cites it and adds only the wiring.  If the
two ever disagree, PF46 wins and this file is the bug.

**Depends on:** PF46, the `ingot4-netlist` blocks (ALU, accumulator+carry,
register file, program counter, return stack, decoder, `jcn_taken`), the
`hnl-builder` kit, the HNL simulator in `hardware-vm`.

---

## 1. The one-paragraph version

The top level adds exactly three things to the six blocks: a **fetch phase**
flop, an 8-bit **instruction register** (IR) and a **HALTED** flop; plus a
handful of multiplexers (operand selection, jump-target selection, the debug
peek).  Every clock the CPU shows `PC` on `rom_addr`, samples `rom_data`, and
retires either a whole one-byte instruction (1 clock) or half of a two-byte
instruction (the other half retires on the next clock).  `HLT` sets HALTED,
which gates every state-changing control line to 0 until reset.

```text
                    rom_data[8]                       test
                        |                               |
        phase ---> cur = phase ? IR : rom_data          |
                        |                               |
                  +-----v------+  control lines         |
                  |  decoder   +-----------------------+|
                  +-----+------+    gated by run = !halted
   +--------------------+--------------------------+    |
   |                    |                          |    |
   v                    v                          v    v
+----------+  Rn  +-----------+ result,cy +-------------------+  taken
| regfile  +----->|   ALU     +---------->| ACC + CY          +--> jcn_taken
| 16 x 4   |<--+  | (4-bit)   |<----------+ (5 flops)         |
+----------+ XCH  +-----------+  a = ACC  +-------------------+
                                  |
   rom_addr[W] <-- PC (W flops) <-+-- load_val = ret ? stack.top
                  | pc.next            : jump ? {IR[3:0], rom_data}
                  v  (return address)    : {page(pc.next), rom_data}
             return stack 3 x W
```

---

## 2. Ports

`build_top(width)` builds module `ingot4_top_w{W}` with `W = 8` (Tiny Tapeout
profile) or `W = 12` (architectural / FPGA profile); the crate accepts
`1..=16` like the PC block, and the two named widths are the tested ones.

| Port | Dir | Width | Meaning |
|---|---|---:|---|
| `clk` | in | 1 | Clock.  Every flop samples on the rising edge. |
| `rst` | in | 1 | **Asynchronous, active high** reset of *every* flop (see section 7).  The Tiny Tapeout wrapper inverts `rst_n`. |
| `rom_data` | in | 8 | The byte the external ROM returns for `rom_addr`.  While HALTED, bits `[3:0]` are the register-peek select instead (section 9). |
| `test` | in | 1 | The 4004 `TEST` pin, JCN condition bit 0 (PF46 section 4.2). |
| `rom_addr` | out | W | `PC`, combinational from the PC flops.  The ROM must answer in the same clock (PF46 section 6.1). |
| `dbg` | out | 4 | `ACC`; while HALTED, `R[rom_data[3:0]]` (the debug peek, PF46 section 7.4). |
| `cy` | out | 1 | The carry flop. |
| `halted` | out | 1 | The HALTED flop. |
| `phase` | out | 1 | The fetch-phase flop: 1 means the byte on `rom_data` this clock is the **second** byte of a two-byte instruction. |

Mapping to the Tiny Tapeout pin map (PF46 section 7.3, `W = 8`):
`ui_in = rom_data`, `uo_out = rom_addr`, `uio[3:0] = dbg`, `uio[4] = cy`,
`uio[5] = halted`, `uio[6] = phase`, `uio[7] = test` (input).  The wrapper is a
renaming layer and adds no logic.  At `W = 12` the FPGA wrapper owns the ROM;
the core is the same netlist.

**ROM model (the contract the harness and any wrapper must honour).**  An
address with no programmed byte reads `0x00`, which decodes as `NOP` (PF46
section 4.3: "what an unprogrammed ROM reads").  Addresses are `W` bits and
wrap modulo `2^W`.

---

## 3. State and the flip-flop budget

PF46 section 5 budgets 129 flops at `W = 12` and 113 at `W = 8`.  The top
level owns these; the blocks own the rest.

| State | Owner | Flops (`W`) |
|---|---|---:|
| `R0..R15` | register file | 64 |
| `ACC`, `CY` | accumulator + carry | 5 |
| `PC` | program counter | W |
| return stack: 3 entries + 2-bit pointer | return stack | 3W + 2 |
| fetch phase | top | 1 |
| instruction register `IR[7:0]` | top | 8 |
| `HALTED` | top | 1 |
| **Total** | | **81 + 4W** |

Written out: `64 + 5 + W + (3W + 2) + 1 + 8 + 1 = 81 + 4W`, which is
**113 at `W = 8`** and **129 at `W = 12`**, matching PF46 section 5.

---

## 4. One clock, precisely

Let `run = NOT halted`, `cur = phase ? IR : rom_data`, and let the decoder
(`decode` in `src/decoder.rs`) take `(cur, phase)`.  The decoder already makes every output 0
in phase 1 unless the instruction is a two-byte one (its `phase` gating, see
`src/decoder.rs`).

### 4.1 Phase table

| `phase` | byte on `rom_data` is | `cur` | Instruction kind | What the clock does |
|---|---|---|---|---|
| 0 | first (or only) byte | `rom_data` | one byte | execute it; `PC <- PC + 1` |
| 0 | first byte | `rom_data` | two byte (`JCN FIM JUN JMS`) | `IR <- rom_data`, `phase <- 1`, `PC <- PC + 1` |
| 1 | second byte | `IR` | two byte | execute with `rom_data` as operand; `phase <- 0`, `PC <- PC + 1` or jump target |

So a one-byte instruction costs **1 clock** and a two-byte instruction costs
**2 clocks**, exactly PF46 section 4.2's `Clocks` column.  An **instruction
boundary** is the end of the clock that executes an instruction: after a
phase-0 clock whose `next_phase` was 0, or after a phase-1 clock.  Equivalently,
after a clock the machine is at a boundary iff the `phase` flop reads 0.  A
`HLT` clock is a boundary; clocks after it (HALTED) are not instructions.

### 4.2 Control gating

Every state-changing control line is ANDed with `run`:

```text
 acc_we, cy_we, xch_we, fim_we, push, pop(ret), next_phase, halt   <-  decoder & run
 PC enable  = run
 PC load    = run & ( ret | jump | (jcn & taken) )
```

Gating the *write enables* (rather than freezing the clock) keeps every flop
on the same clock net, which `hardware-vm` requires and which is the standard
cell style for the Tiny Tapeout flow.

### 4.3 Datapath selections

```text
 register read address  raddr = halted ? rom_data[3:0] : cur[3:0]      (peek, section 9)
 ALU operand B          b     = b_imm ? cur[3:0] : R[raddr]             (LDM, BBL immediate)
 register write port 0  we = xch | fim   addr = cur[3:0]
                        data = fim ? rom_data[7:4] : ACC                (XCH / FIM high nibble)
 register write port 1  we = fim         addr = {cur[3:1], 1}
                        data = rom_data[3:0]                            (FIM low nibble)
 JCN condition          taken = jcn_taken(cur[3:0], ACC == 0, CY, test)
 stack push data        din  = pc.next   (= PC + 1 = address after the 2-byte JMS)
 PC load value          load_val = ret  ? stack.top
                                 : jump ? {IR[3:0], rom_data}            (JUN, JMS: 12 bits)
                                 :        {pc.next[W-1:8], rom_data}     (JCN: page of the NEXT instruction)
```

At `W = 8` the `JUN`/`JMS` target is `rom_data` alone (the `IR[3:0]` address
bits above `W` do not exist) and the JCN page field is empty, so every JCN
target is in-page by construction (PF46 section 7.2).  At `W = 12` the JCN page
is `pc.next[11:8]` which equals `(address of JCN + 2) & 0xF00`, the value both
oracles use (PF46 section 6.1).  Because `JMS` pushes `pc.next` in its second
clock, `PC` has already advanced past the first byte, so the pushed value is the
address of the instruction after the `JMS`, with no `+2` adder.

---

## 5. HALTED

* **Entering.**  The clock that executes `HLT` (phase 0, `run = 1`) sets
  `halted <- 1`.  On that same clock `PC` still advances (`run` was 1), so
  after `HLT` at address `a`, **`PC = a + 1`**.  This is what the oracles do
  (`intel4004-simulator` leaves `pc = a + 1` after `HLT`; every golden
  `expect.json` has `pc = 3` for a `HLT` at address 2) and it is the reading of
  PF46 section 4.2's "`PC` frozen": frozen *from then on*.
* **While HALTED.**  Every gated line is 0, so `PC`, `ACC`, `CY`, `R0..R15`,
  the stack, `IR` and `phase` hold, whatever `rom_data` does.  This matters
  because `rom_data[3:0]` is repurposed as the peek select.  The outputs
  `rom_addr`, `cy` and `halted` stay valid; `dbg` shows the peeked register.
* **Leaving.**  Only `rst`.  There is no resume, no interrupt (PF46 section 1).

---

## 6. Two-byte instructions and the instruction register

`IR` is an 8-bit register with a write enable (`next_phase & run`).  It
captures the **first** byte; the decoder re-decodes it in phase 1 (that is why
all 8 bits are kept, not only the low nibble).  `IR` is reset like every other
flop.  `IR` is only read in phase 1 and holds its value in phase 0 unless a
new two-byte instruction starts, so a stale `IR` is never observable.

---

## 7. Reset

`rst = 1` asynchronously clears **all** flops to 0 (PF46 section 5 and open
question Q5, answered "reset"): `PC, ACC, CY, R0..R15` (all 64), the stack
entries and its pointer, `phase`, `IR`, `HALTED`.  The first clock after `rst`
falls fetches `rom_data = ROM[0]`.  `rst` dominates the clock (the simulator's
async-reset rule); the harness asserts it for one evaluation, then releases it
before the first rising edge.

---

## 8. ROM port timing

`rom_addr` is a pure function of the PC flops, and `rom_data` must be a pure
function of `rom_addr`, valid before the next rising edge.  The harness
(`TopCpu`) models this: before every clock it reads `rom_addr`, looks the byte
up (`0x00` when out of range), drives `rom_data`, then ticks.  Cycle counts
are not compared with the oracles (PF46 section 10.1).

---

## 9. The debug peek

PF46 section 7.4 specifies the *function*; the wiring here is two 4-bit
`MUX2` banks (8 cells):

```text
 raddr = halted ? rom_data[3:0] : cur[3:0]       (select which register the read mux sees)
 dbg   = halted ? R[raddr]      : ACC            (what appears on uio[3:0])
```

While running, `raddr = cur[3:0]` is the opcode's own register field, so the
peek costs nothing at run time.  The peek is netlist-only logic (the oracles
have no such pin); it is verified by the unit tests (reading all 16 registers
of a halted machine), not by lock-step.

---

## 10. Verification contract

### 10.1 Normalisation (what "agree" means)

After every instruction boundary the harness compares, against
`intel4004-simulator` stepped once per retired instruction:

`(pc, acc, carry, r0..r15, stack_ptr, stack_slots, halted)`

with these normalisations (PF46 section 10.1):

1. `pc` compared **modulo `2^W`** (the oracle is 12 bits and does not wrap).
2. `stack_ptr` is equal as an integer.  The kit's stack keeps its pointer **on
   the top entry** (push: `ptr <- ptr + 1`, then write the slot), the oracle's
   pointer is **next-write** (write the slot, then `ptr <- ptr + 1`).  Slot `k`
   of the kit is slot `k - 1 (mod 3)` of the oracle; the harness compares
   `kit[(k + 1) % 3]` with `oracle[k]`, each modulo `2^W`.  Observable
   behaviour (what `BBL` pops, including after wrap-around) is identical.
3. Clock counts are not compared.
4. `halted` is compared; after the oracle halts, the netlist must also have
   halted and the final states must agree.

### 10.2 Where the netlist and the oracle are *defined* to differ

The netlist is the 21-opcode Ingot-4 subset; the oracle is the whole 4004.
Bytes outside the subset decode as one-byte `NOP` in the netlist (PF46 section
4.3), while the oracle implements some (`INC`, `ISZ`, `SRC`, ...) and rejects
others (`0x02..=0x0F`, `0xFE`, `0xFF`).  The oracle also stops with an error
at `pc >= 4096` where the netlist wraps.  Lock-step comparison is therefore
only meaningful while the oracle is executing an in-subset instruction at an
in-range address; the fuzz harness stops comparing (but keeps running the
netlist) at the first out-of-subset instruction and records that it did.

### 10.3 Golden corpus

G1-G7, G5e and U1 (PF46 section 10.3; bytes in
`code/specs/data/ingot4/golden/`) run on the netlist at `W = 8` and `W = 12`
under 10.1, plus the final-state tables.  G1 is the hard requirement.  A 4-deep
call program (the fourth `JMS` overwrites the oldest return address) must wrap
exactly like the oracle (PF46 section 5).

### 10.4 Hostile ROM contents

The harness takes any `&[u8]` as ROM (any length, any bytes, including
programs that jump to or fall off the end, or sit in a tight `JUN` loop) and a
**clock budget**.  It never panics, never indexes out of range, and always
terminates in at most the budget: a run ends with `Halted`, `ClockLimit`, or a
typed error, never a hang.

---

## 11. Decisions this file makes (PF46 is silent or ambiguous)

| # | Question | Decision |
|---|---|---|
| D1 | Reset polarity and style | Active-high, asynchronous, all flops (the blocks' convention; wrapper inverts `rst_n`). |
| D2 | Where is `PC` after `HLT`? | `a + 1`, then frozen (matches the oracles and every golden `expect.json`). |
| D3 | How does HALTED freeze the machine? | Gate every write enable and the PC enable with `run`; the clock is never gated. |
| D4 | Peek select and pins | `rom_data[3:0]` while HALTED (PF46 section 7.3), output on `dbg`; `dbg = ACC` otherwise. |
| D5 | Unprogrammed ROM | Reads `0x00` (`NOP`); out-of-range reads return `0x00` in the harness. |
| D6 | `JUN`/`JMS` at `W = 8` | Target is the operand byte only; address bits above `W` are dropped. |
| D7 | Opcode set | The 21 opcodes the six blocks decode (PF46 section 4.2 Tier A+B plus `CMC RAL RAR TCC CLB`); everything else is a one-byte `NOP`. |
| D8 | Instance hierarchy | The six blocks appear as module instances (`u_alu`, `u_acc`, `u_regs`, `u_pc`, `u_stack`, `u_dec`, `u_jcn`); feedback loops that must cross an instance boundary use one `BUF` per bit (the kit cannot drive a pre-allocated wire from an instance output), counted separately as "glue". |
| D9 | `TEST` pin | A top-level input, `0` in all golden runs. |
