# `ingot4-netlist`

The six blocks of **Ingot-4**, our own 4-bit CPU (spec PF46), written as
**gate-netlist generators** on the [`hnl-builder`](../hnl-builder) kit and verified
against the `intel4004-gatelevel` oracle by simulating the generated netlists on
[`hardware-vm::hnl`](../hardware-vm).

Ingot-4 is the 21-opcode subset of the Intel 4004 that the Nib compiler emits,
executed one byte per clock.  This crate has two halves: the **blocks** (ALU,
accumulator + carry, register file, program counter, return stack, decoder; each
verified alone against the oracle) and, new in 0.2.0, the **top level**
(`build_top`, spec [PF46d](../../../specs/PF46d-ingot-4-top-level.md)) that wires
the six blocks into a CPU, plus `TopCpu`, a ROM-fed harness that runs it on the
HNL simulator.  The golden programs G1-G7, G5e and U1 match
`intel4004-simulator` after every instruction (see "The top level" below).

Block interconnect (the top level adds the fetch phase, IR and HALTED around it):

```text
                    byte ─► cur = phase ? IR : byte
                                │            phase
                          ┌─────▼─────┐      │
                          │  decoder  ◄──────┘     alu_op, b_imm, acc_we, cy_we,
                          │ (78 cells)├──────────► xch_we, fim_we, push, ret,
                          └─────┬─────┘            jump, jcn, halt, next_phase
      ┌─────────────────────────┼──────────────────────────────────────┐
      ▼                         ▼                                      ▼
┌────────────┐  Rn   ┌────────────────┐ result, cy_out  ┌──────────────────────┐
│ register   ├──────►│      ALU       ├────────────────►│ accumulator + carry  │
│ file 16×4  │       │  (109 cells)   │◄────────────────┤  (10 cells, 5 flops) │
│ 64 flops   │◄──────┤ a = ACC, cy    │   ACC, CY       └──────────────────────┘
└────────────┘ XCH/FIM└───────────────┘
      ┌───────────────────────┐ pc.next (JMS push)   ┌────────────────────────┐
      │ program counter W flop├─────────────────────►│ return stack 3 × W     │
      │ + incrementer         │◄─────────────────────┤ (push, pop, wraps)     │
      └───────────────────────┘ stack top (BBL)      └────────────────────────┘
```

Each block comes in the three forms the kit uses everywhere:

| form | example | what it does |
|---|---|---|
| inline | `alu(&mut b, &op, &a, &x, cy)` | appends the gates straight into your builder |
| module | `alu_module(&mut b)` | defines (once) an HNL module and returns its name |
| instance | `alu_inst(&mut b, "u_alu", &op, &a, &x, cy)` | defines the module if needed and instantiates it |

```rust
use hnl_builder::NetlistBuilder;
use ingot4_netlist::{alu, alu_op};

let mut b = NetlistBuilder::new("add_demo");
let a = b.input("a", 4);
let x = b.input("b", 4);
let cy = b.input_bit("cy");
let op = b.konst_bus(u64::from(alu_op::ADD), 4);
let out = alu(&mut b, &op, &a, &x, cy);
b.output_bus("result", &out.result);
b.output_sig("cy_out", out.cy_out);
let netlist = b.finish().expect("valid build");   // Err(BuildError) on misuse
assert!(netlist.validate().ok());
```

**Errors.**  Every function takes the builder by `&mut` and **never panics**: a
bad width, a wrong-width bus, an out-of-range parameter or an exhausted budget
becomes the builder's *sticky error* (the first one wins, every later call is
inert) and is returned by `finish()`.  Blocks return an empty bus and a
placeholder signal after a failure.  Bit order is **LSB first** everywhere.

## The top level (`build_top`, `TopCpu`)

```rust
use ingot4_netlist::{build_top, TopCpu};

let nl = build_top(8).expect("W = 8 (Tiny Tapeout) or 12 (architectural)");
assert!(nl.validate().ok() && nl.flatten().unwrap().validate().ok());

let mut cpu = TopCpu::build(12).unwrap();      // the CPU on hardware-vm::hnl
let rom = [0xD5, 0xB2, 0xD7, 0x82, 0x01];      // LDM 5; XCH R2; LDM 7; ADD R2; HLT
let run = cpu.run(&rom, 1_000).unwrap();       // bounded: always returns
assert_eq!(run.retired, 5);
assert_eq!((cpu.state().acc, cpu.state().regs[2]), (12, 5));
assert_eq!(cpu.peek(2).unwrap(), 5);           // the debug peek (needs HALTED)
```

```text
                    rom_data[8]                          test
                        |                                  |
        phase ---> cur = phase ? IR : rom_data             |
                        |                                  |
                  +-----v------+   alu_op b_imm acc_we cy_we xch fim
                  |   u_dec    +-- push ret jump jcn halt next_phase  (state-changing
                  +-----+------+                           lines are AND run = !HALTED)
       +----------------+--------------------------------+
       v                v                                v
  +---------+  Rn  +---------+ result,cy_out  +----------------+   +--------+
  | u_regs  +----->|  u_alu  +--------------->| u_acc  ACC+CY  +-->| u_jcn  |-- taken
  | 16 x 4  |<-----+ a = ACC |<---------------+ (5 flops)      |   +--------+
  +---------+ XCH  +---------+     ACC, CY    +----------------+
   rom_addr[W] <-- u_pc (W flops) --next--> u_stack (3 x W) --top--+
                      ^   load_val = ret ? top                     |
                      |              : jump ? {IR[3:0], rom_data} |
                      +--------------: {page(next), rom_data} <----+
        extra state owned by the top: phase (1 flop), IR (8), HALTED (1)
```

**Clocks per instruction:** one clock per byte fetched (PF46 section 6.1): a
one-byte instruction takes 1 clock, a two-byte one (`JCN FIM JUN JMS`) takes 2
(phase 0 latches the first byte into `IR`, phase 1 executes with the second byte
on `rom_data`).  `HLT` sets `HALTED`; every write enable and the PC enable are
ANDed with `run = NOT HALTED`, so a halted machine is frozen whatever the ROM
pins do, and only `rst` releases it.  After `HLT` at `a` the PC is `a + 1`.

**Ports** of `ingot4_top_w{W}` (the Tiny Tapeout pin map of PF46 section 7.3 is a
renaming of these):

| port | dir | width | meaning |
|---|---|---:|---|
| `clk` | in | 1 | rising-edge clock |
| `rst` | in | 1 | asynchronous, active high; clears **every** flop (all 64 register bits too) |
| `rom_data` | in | 8 | byte for `rom_addr`; while HALTED bits `[3:0]` are the peek select |
| `test` | in | 1 | JCN `TEST` pin |
| `rom_addr` | out | W | `PC` (8 = Tiny Tapeout profile, 12 = FPGA / architectural) |
| `dbg` | out | 4 | `ACC`; while HALTED `R[rom_data[3:0]]` |
| `cy`, `halted`, `phase` | out | 1 | carry, HALTED, fetch phase (1 = second byte on `rom_data`) |

**Hierarchy and glue.**  The blocks are module instances (`u_dec`, `u_alu`,
`u_acc`, `u_regs`, `u_pc`, `u_stack`, `u_jcn`).  The kit cannot drive a
pre-allocated wire from an instance output, and gathers a multi-net bus fed into
an instance with one `BUF` per bit, so the top carries 58 (W = 8) or 66 (W = 12)
`BUF` cells of glue; they are counted separately below and a synthesis tool
removes them.

### Cell and flip-flop counts (flattened)

Regenerate with `cargo run --release -p ingot4-netlist --example top_counts`;
`tests/test_top.rs::counts_are_consistent_and_match_the_documented_blocks`
recomputes them and asserts the identities below.

| part | W = 8 cells / flops | W = 12 cells / flops |
|---|---:|---:|
| decoder (`u_dec`) | 78 / 0 | 78 / 0 |
| ALU (`u_alu`) | 109 / 0 | 109 / 0 |
| accumulator + carry (`u_acc`) | 10 / 5 | 10 / 5 |
| register file 16 x 4 (`u_regs`) | 340 / 64 | 340 / 64 |
| program counter (`u_pc`) | 31 / 8 | 47 / 12 |
| return stack, depth 3 (`u_stack`) | 97 / 26 | 129 / 38 |
| `jcn_taken` (`u_jcn`) | 5 / 0 | 5 / 0 |
| top glue: phase, IR, HALTED, gating, muxes, `BUF`s | 133 / 10 | 149 / 10 |
| &nbsp;&nbsp;of which `BUF` | 58 | 66 |
| &nbsp;&nbsp;of which control logic and flops | 75 | 83 |
| **total** | **803 / 113** | **867 / 129** |

The flop totals are PF46 section 5's budget (`81 + 4W`): 113 and 129.

### Verification results

Every instruction boundary of every run compares `(pc mod 2^W, acc, carry,
R0..R15, stack pointer, stack slots, halted)` against `intel4004-simulator`
(`tests/test_top.rs`, `tests/common/lockstep.rs`).  The stack slots are compared
after renumbering the kit's top-pointer to the oracle's next-write pointer
(PF46d section 10.1).

| program | instructions | clocks | max call depth | result at W = 8 and W = 12 |
|---|---:|---:|---:|---|
| G1 | 11 | 12 | 1 | identical at every boundary; R1..R4 = 0 5 7 12 |
| G2 | 31 | 32 | 1 | identical; Fibonacci in R3..R9 |
| G3 | 15 | 17 | 2 | identical; nested call and return |
| G4 | 5 | 8 | 1 | identical; FIM |
| G5 | 21 | 24 | 1 | identical (the "wrong arm", PF46 3.3-3, is reproduced) |
| G5e | 20 | 22 | 1 | identical |
| G6 | 101 | 112 | 2 | identical; the `for` loop |
| G7 | 180 | 196 | 1 | identical; the Fibonacci loop |
| U1 | 15 | 15 | 0 | identical; CLC / TCC / CMC |

**No program diverged.**  Final states also equal each program's committed
`expect.json`, the Nib sources compile to the committed images (checked in
`nib-compiler`'s own `tests/ingot4_golden.rs`; this crate does not depend on
the LANG106-frozen compiler), and the hierarchical and flattened netlists produce the same state
clock by clock on all nine programs.

* **Call depth.**  A 3-deep chain returns cleanly and halts.  A 4-deep chain
  overwrites the oldest return address (the one `HLT` needs): the machine never
  halts and stays in lock-step with the oracle for 60 instructions.
* **Hostile ROMs** (`tests/hostile_top.rs`): all 256 one-byte ROMs, every
  two-byte-opcode ROM with all 256 operands, empty / self-loop / 1 MiB ROMs, and
  seeded random ROMs run bounded (`TopCpu::run(rom, max_clocks)` can never run
  longer than `max_clocks`) without a panic.  Wherever the oracle defines the
  behaviour (an in-subset instruction at an in-range address) the netlist
  agrees at every boundary: about 25 000 instructions of fully random bytes and
  56 000 of random in-subset programs, both widths.  Where the two are *defined*
  to differ (PF46d section 10.2: out-of-subset opcodes, the oracle's missing
  PC wrap) the comparison stops and the netlist keeps running.

## The blocks

### ALU (`alu`, `alu_module`, `alu_inst`)

Inputs `op[4]`, `a[4]` (ACC), `b[4]` (Rn, or the immediate of LDM/BBL; the caller
muxes it, the decoder's `b_imm` says which) and `cy`; outputs `result[4]`,
`cy_out`.  The ALU always computes both; the decoder's `acc_we` / `cy_we` decide
whether they are latched.

```text
 op  name    result                cy_out      used by
 --  ------  --------------------  ----------  ---------------------------
  0  HOLD    a                     cy          NOP, JCN, FIM, ... (no write)
  1  PASS_B  b                     cy          LDM, LD, XCH, BBL
  2  ADD     a + b + cy            carry out   ADD
  3  SUB     a + ~b + ~cy          carry out   SUB   (cy_out 1 = no borrow)
  4  IAC     a + 1                 a == 15     IAC
  5  CMA     ~a                    cy          CMA
  6  CLC     a                     0           CLC
  7  CMC     a                     ~cy         CMC
  8  TCC     {0,0,0,cy}            0           TCC
  9  CLB     0                     0           CLB
 10  RAL     {a2,a1,a0,cy}         a3          RAL  (rotate left through cy)
 11  RAR     {cy,a3,a2,a1}         a0          RAR  (rotate right through cy)
 12  TCS     9 + cy = {1,0,cy,~cy} 0           TCS
13-15 reserved: behave as HOLD
```

One ripple adder serves ADD, SUB and IAC by operand conditioning (`b -> b`,
`~b`, `0`; carry-in `cy`, `~cy`, `1`); everything else is AND-OR routing of
one-hot op lines.  CLB needs no op line of its own: "no candidate selected"
already gives 0 (building one would be a dead cell; the mutation sweep found
exactly that).  Checked **exhaustively** over all `op x a x b x cy` (8 192
vectors) against the `intel4004-gatelevel` CPU executing the matching
instruction (`LD R3`, `ADD R3`, `SUB R3`, `IAC`, ...).

### Accumulator + carry (`acc_cy`)

`d[4]`, `acc_we`, `cy_d`, `cy_we`, `clk`, `rst` -> `acc[4]`, `cy`.  A `MUX2` in
front of each `DFF_R` holds the value unless its write enable is 1; reset is
asynchronous, active high.  Checked against the oracle's `Accumulator` and
`CarryFlag`.

### Register file (`regfile`)

16 x 4 flops, **1 read port, 2 write ports**.  Port 0 is `XCH` (ACC -> Rn) and
the high half of `FIM`; port 1 is the low half of `FIM`, so `FIM Pp,D` writes
`R(2p) <- D[7:4]` and `R(2p+1) <- D[3:0]` in one clock.  Same-register ties go to
port 1.  All 64 flops have a reset (PF46 Q5).  Checked against the oracle's
`RegisterFile`, including pair writes.

### Program counter (`pc`, generic over `W`)

```text
  rst load en | next pc
  ------------+--------------------------
   1   x   x  | 0 (asynchronous)
   0   1   x  | load_val   (jumps beat counting)
   0   0   1  | pc + 1 (mod 2^W)
   0   0   0  | pc         (HALTED)
```

`W` flops + a half-adder incrementer (carry-in is `en`, so holding is free; the
unused top carry is *not* built: `4W - 1` cells) + `W` load muxes.  `W` is the
length of `load_val`, `1..=16` (`MAX_PC_WIDTH`); `W = 8` is the Tiny Tapeout
profile, `W = 12` the architectural width.  The extra output `next = pc + en` is
the incrementer's own output: with `en = 1` it is the **JMS return address** and
the page source for JCN, at no extra cost.

### Return stack (`return_stack`, `return_stack_n`; depth 3, generic over `W`)

Three `W`-bit entries and a pointer that counts modulo 3 (the kit's `stack`).
`push` writes `din`; `pop` retires `top`; `top` is combinational (the value `BBL`
loads).  **A fourth nested call overwrites the oldest return address** and
popping an empty stack wraps: no overflow trap, exactly like the oracle.  Push
beats pop.  `return_stack_n` takes an explicit depth `1..=16`.

### Decoder (`decode`, `decode_module`, `decode_inst`)

Inputs `op[8]` (the fresh byte in phase 0, the instruction register in phase 1)
and `phase`; pure combinational logic.

| byte | opcode | phase 0 asserts | phase 1 asserts |
|---|---|---|---|
| `0x00` | NOP | nothing | nothing |
| `0x01` | HLT | `halt` | nothing |
| `0x1C` | JCN | `next_phase` | `jcn` (combine with `jcn_taken`) |
| `0x2P` (P even) | FIM | `next_phase` | `fim_we` |
| `0x4A` | JUN | `next_phase` | `jump` |
| `0x5A` | JMS | `next_phase` | `jump`, `push` |
| `0x8R` | ADD | `alu_op=ADD`, `acc_we`, `cy_we` | nothing |
| `0x9R` | SUB | `alu_op=SUB`, `acc_we`, `cy_we` | nothing |
| `0xAR` | LD | `alu_op=PASS_B`, `acc_we` | nothing |
| `0xBR` | XCH | `alu_op=PASS_B`, `acc_we`, `xch_we` | nothing |
| `0xCN` | BBL | `alu_op=PASS_B`, `b_imm`, `acc_we`, `ret` | nothing |
| `0xDN` | LDM | `alu_op=PASS_B`, `b_imm`, `acc_we` | nothing |
| `0xF0` | CLB | `alu_op=CLB`, `acc_we`, `cy_we` | nothing |
| `0xF1` | CLC | `alu_op=CLC`, `cy_we` | nothing |
| `0xF2` | IAC | `alu_op=IAC`, `acc_we`, `cy_we` | nothing |
| `0xF3` | CMC | `alu_op=CMC`, `cy_we` | nothing |
| `0xF4` | CMA | `alu_op=CMA`, `acc_we` | nothing |
| `0xF5` | RAL | `alu_op=RAL`, `acc_we`, `cy_we` | nothing |
| `0xF6` | RAR | `alu_op=RAR`, `acc_we`, `cy_we` | nothing |
| `0xF7` | TCC | `alu_op=TCC`, `acc_we`, `cy_we` | nothing |
| `0xF9` | TCS | `alu_op=TCS`, `acc_we`, `cy_we` | nothing |
| everything else | NOP | nothing (one byte) | nothing |

Outputs: `alu_op[4]`, `b_imm`, `acc_we`, `cy_we`, `xch_we`, `fim_we`, `push`,
`ret`, `jump`, `jcn`, `halt`, `next_phase`.  Checked for **all 256 bytes in both
phases**.  The JCN condition test needs ACC and CY, so it is the separate block
`jcn_taken(cond, acc_zero, cy, test)` (5 cells; checked exhaustively and against
the oracle CPU's `JCN`).

## Module names are checked, not trusted

Each `*_module` builder defines its module once, with `NetlistBuilder::define_once`.  A netlist
that already holds another circuit under that name (or under the name of a module the block
instantiates) gets `BuildError::ModuleExists`, never the foreign circuit (#23056).

## Cell and flip-flop counts

Flattened (hierarchy expanded), regenerate with
`cargo run -p ingot4-netlist --example cell_counts`.

| block | W = 8 cells / flops | W = 12 cells / flops | formula |
|---|---:|---:|---|
| ALU | 109 / 0 | 109 / 0 | width-independent (4-bit) |
| accumulator + carry | 10 / 5 | 10 / 5 | 2 per flop |
| register file 16x4, 1R2W | 340 / 64 | 340 / 64 | width-independent |
| program counter | 31 / 8 | 47 / 12 | 4W - 1 |
| return stack, depth 3 | 97 / 26 | 129 / 38 | 3W + 2 flops |
| decoder | 78 / 0 | 78 / 0 | width-independent |
| `jcn_taken` (extra helper) | 5 / 0 | 5 / 0 | |

State flops of the whole CPU (PF46 section 5): 113 at W = 8 and 129 at W = 12;
the mini-core in `tests/test_integration.rs` has exactly those (64 + 5 + W +
(3W + 2) + HALTED + phase + 8 IR) and the test asserts it.  Compared with the
frozen Python lane (ALU 55, regfile 271, stack 78 at W = 8) this ALU does more
(it covers all 12 ALU ops of the 21-opcode ISA, the old one only the original
14 opcodes) and the register file has a second write port for FIM.

## Where this crate and the oracle disagree (PF46 wins)

`intel4004-gatelevel` models the whole 4004; Ingot-4 v1 is a 21-opcode subset
with PF46's own rules.  Every difference is modelled in the tests
(`tests/test_decoder.rs`, `tests/observed.rs`):

| difference | oracle | this crate (PF46) |
|---|---|---|
| bytes `0x02..=0x0F`, `0xFE`, `0xFF` (16 bytes) | `UnknownOpcode` error | **NOP** (a stray byte never wedges the machine) |
| `INC`, `ISZ`, `SRC`, `FIN`, `JIN`, the `0xE_` I/O page, `DAC`, `STC`, `DAA`, `KBP`, `DCL` (77 bytes in total) | implemented | **NOP** (out of v1 scope, PF46 4.3 tier D) |
| `ISZ` (`0x7_`) length | two bytes | **one** byte (it is a NOP) |
| `SRC` (odd `0x2_`) | one-byte instruction with effect | one-byte NOP; FIM takes even nibbles only |
| JCN `TEST` pin | hard-wired 0 | an input of `jcn_taken` (agrees for `test = 0`) |
| reserved ALU op codes 13..=15 | (not an oracle concept) | behave as `HOLD` |
| stack slot numbering | push writes slot `ptr`, then `ptr+1` | the kit keeps `ptr` **on the top entry**; slot `k` here = slot `k-1` there.  The observable behaviour (`top`, the popped value, and the pointer value) is identical, checked every cycle |
| PC width | 12 bits only | `W` = 8 or 12 (and `1..=16`); the oracle is compared with masked values at `W = 8` |

## Hostile inputs: what cannot go wrong, and the evidence

Everything this crate accepts is treated as hostile: widths (`0`, `1`, `16`,
`17`, `65 536`, `1 << 40`, `usize::MAX`), stack depths, buses of the wrong width,
signals from another builder, and caller-chosen instance names.

* **No panics.**  The kit's sticky-error design: the first error is kept, every
  later call returns a placeholder and allocates nothing; `finish()` returns it.
* **Width policy.**  PC and stack widths `1..=16` (`MAX_PC_WIDTH`), stack depth
  `1..=16` (`MAX_STACK_DEPTH`), every fixed-width bus checked with
  `check_eq` *before* any cell is emitted.
* **Budget before work.**  Each block reserves its cell budget up front, so a
  builder near its cap refuses *before* emitting anything
  (`hostile_resource`); hierarchy amplification is counted by the kit, not
  expanded.
* **Names** match `[A-Za-z_][A-Za-z0-9_]*`, at most 128 bytes (kit); nothing else
  is ever emitted.
* `#![forbid(unsafe_code)]`; no capabilities (`required_capabilities.json`);
  the committed `effect_certificate.json` is re-verified by every build.
* The `hostile_*` tests run in **debug and release** (BUILD): in release,
  arithmetic overflow wraps instead of panicking, so the caps must hold without
  debug checks.

Analyzer output (`coding_adventures_ca_capability_analyzer`):

```text
PASS: package 'rust/ingot4-netlist' capability check succeeded (8 files scanned, 40785 bytes)
  WARN: dependency 'hnl-builder' is not analyzed by this tool (VER08a G-1)
SUMMARY unsafe_code=absent inline_assembly=absent foreign_linkage=absent ffi=absent unanalyzed_dependencies=1
PASS: src/capabilities.rs is up to date
PASS: effect certificate for 'rust/ingot4-netlist' verified (label: proved, entry_points: 0, declared_effects: 0)
```

### Weakness matrix (weakness registry v2)

Status vocabulary: `excluded (analyzer)`, `attacked: tested`, `not applicable`
(with reason), `pending: <what closes it>`.  **Nothing is claimed "proved"**: the
certificate's `proved` label covers only the effect set (no capabilities, no
unsafe); bound and arithmetic rows stay `pending` until the Warrant W1/W2 proofs
exist.  Every row names the attack test that runs the attack and asserts what is
observed; a blank cell gives the reason no attack can be expressed.  Test paths
are under `tests/`.

| CWE | class | status | attack test |
|---|---|---|---|
| 416 | Use After Free | excluded (analyzer: `unsafe_code=absent`) | `hostile_fuzz::hostile_random_call_sequences_never_panic`, `hostile_input::hostile_the_builder_is_inert_after_its_first_error` |
| 787 | Out-of-bounds Write | excluded (analyzer); bounds-checked indexing, no unsafe | `hostile_input::hostile_alu_wrong_width_buses`, `hostile_input::hostile_regfile_wrong_width_buses`, `hostile_fuzz::hostile_random_call_sequences_never_panic` |
| 125 | Out-of-bounds Read | excluded (analyzer); same | `hostile_input::hostile_acc_decoder_jcn_wrong_width_buses`, `hostile_input::hostile_foreign_signals_are_refused_not_dereferenced` |
| 415 | Double Free | excluded (analyzer) | `hostile_fuzz::hostile_random_call_sequences_never_panic` |
| 476 | NULL Pointer Dereference | excluded (analyzer); no raw pointers, lookups return `Option` | `hostile_input::hostile_foreign_signals_are_refused_not_dereferenced` |
| 190 | Integer Overflow to Buffer Boundary | attacked: tested; pending: Warrant W1/W2 proof that every size computation is checked | `hostile_input::hostile_pc_and_stack_module_widths_up_to_usize_max`, `hostile_input::hostile_stack_depths`, `hostile_input::hostile_pc_widths_inline`, `hostile_resource::hostile_hierarchy_amplification_is_counted_not_expanded` |
| 78 | OS Command Injection | excluded (analyzer: no `proc` capability) | `hostile_input::hostile_instance_names_are_rejected_by_every_inst_function` (`$(reboot)`, backtick and `;` names) |
| 89 | SQL Injection | not applicable: no SQL engine or query construction | same test (`' OR '1'='1`) |
| 22 | Path Traversal | excluded (analyzer: no `fs` capability) | same test (`../etc/passwd`, `..\windows`) |
| 79 | Cross-Site Scripting (XSS) | not applicable: no HTML/DOM output | same test (`<script>`) |
| 94 | Code Injection / Eval | excluded (analyzer: compiled, no dynamic eval) | same test (`{{7*7}}`, `__import__('os')`) |
| 116 | Improper Output Encoding | attacked: tested (names restricted to `[A-Za-z0-9_]` before emission; JSON written by serde) | `hostile_input::observed_accepted_instance_names_are_emitted_verbatim` |
| 117 | Log Injection | excluded (analyzer: no logging capability); error text is escaped and clipped | `hostile_input::hostile_instance_names_are_rejected_by_every_inst_function` (`assert_inert` on the `Display` and `Debug` text) |
| 400 | Uncontrolled Resource Consumption | attacked: tested; pending: Warrant W1/W2 linear step bound | `hostile_resource::hostile_every_block_refuses_before_emitting_when_the_budget_is_too_small`, `hostile_resource::hostile_the_maximum_accepted_blocks_stay_small`, `hostile_resource::hostile_hierarchy_amplification_is_counted_not_expanded` |
| 409 | Decompression Bomb | not applicable: no decompression; nearest analogue (hierarchy amplification) probed | `hostile_resource::hostile_hierarchy_amplification_is_counted_not_expanded` |
| 674 | Uncontrolled Recursion | attacked: tested (every generator is a loop over a fixed range; user module nesting is cut by the kit's depth limit); pending: Warrant W1/W2 proof | `hostile_resource::hostile_no_recursion_in_any_generator` |
| 1333 | Inefficient Regular Expression (ReDoS) | excluded (analyzer: no regex, no regex dependency); name validation is a plain character loop | `hostile_input::hostile_long_names_are_rejected_by_length` (1 MiB name) |
| 407 | Inefficient Algorithmic Complexity | attacked: tested; pending: Warrant W1/W2 complexity bound | `hostile_resource::hostile_repeated_module_definitions_are_idempotent` (100 000 requests, one definition) |
| 208 | Observable Timing Discrepancy | not applicable: no secret operand exists; a netlist generator processes public structure | (blank: no attack can be expressed; see status) |
| 330 | Use of Insufficiently Random Values | excluded (analyzer: no `rand` capability); fully deterministic, test seeds are caller-supplied | `test_integration::building_twice_gives_identical_netlists_and_json_round_trips` |
| 327 | Use of Broken or Risky Cryptographic Algorithm | not applicable: no cryptography | (blank: no attack can be expressed; see status) |
| 326 | Inadequate Encryption Strength | not applicable: no encryption or keys | (blank: no attack can be expressed; see status) |
| 362 | Concurrent Execution Race Condition | excluded (analyzer: no `thread` capability); all mutation needs `&mut` | `hostile_fuzz::hostile_random_call_sequences_never_panic` (independent builders, no shared state) |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition | not applicable: no fs or process state | (blank: no attack can be expressed; see status) |
| 502 | Deserialization of Untrusted Data | not applicable to this crate (it produces netlists, never reads them); the JSON round trip through `gate-netlist-format` is probed | `test_integration::building_twice_gives_identical_netlists_and_json_round_trips` |
| 1321 | Prototype Pollution | not applicable: Rust has no prototype chain | (blank: no attack can be expressed; see status) |
| 20 | Improper Input Validation | attacked: tested (every width, depth, bus shape, name and signal is validated and rejected with `Err`) | `hostile_input::*` (all), `hostile_fuzz::hostile_random_call_sequences_never_panic` |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) | excluded (analyzer: no unsafe, no transmute, no dynamic dispatch); bit vs bus width confusion probed | `hostile_input::hostile_alu_wrong_width_buses`, `hostile_input::hostile_regfile_wrong_width_buses` |
| 704 | Incorrect Type Conversion or Cast | attacked: tested (no `as` cast of a caller-supplied size; widths are compared as `usize`); pending: Warrant W1/W2 proof | `hostile_input::hostile_pc_and_stack_module_widths_up_to_usize_max` (widths up to `usize::MAX`) |

### `OBSERVED:` behaviours

Asserted, surprising-but-intended (`tests/observed.rs`, `tests/test_decoder.rs`,
`tests/hostile_input.rs`):

* reserved ALU ops 13..=15 are HOLD (`observed_reserved_alu_ops_hold`)
* SUB carry is inverted (carry = no borrow) and IAC carries on wrap (`observed_sub_carry_is_inverted_and_iac_carries_on_wrap`)
* phase 1 gates every decoder output (`observed_phase_one_gates_every_output`)
* SRC is a one-byte NOP and FIM needs an even nibble (`observed_src_is_a_one_byte_nop_and_fim_needs_an_even_nibble`)
* ISZ is a one-byte NOP here; the oracle makes it two bytes (`test_decoder.rs`)
* bytes the oracle rejects (`0x02..=0x0F`, `0xFE`, `0xFF`) are NOPs here (`test_decoder.rs`)
* regfile port 1 wins a same-address write tie (`observed_regfile_port_one_wins_a_tie`)
* stack push beats pop when both are asserted (`observed_stack_push_beats_pop`)
* stack underflow wraps silently (`observed_stack_underflow_wraps_silently`)
* stack pointer reset is visible only through `ptr`, not `top` (`observed_pointer_reset_is_visible_only_through_ptr`)
* reset dominates the clock (`observed_reset_dominates_the_clock`)
* `pc.next = pc + en`, the return address (`observed_pc_next_is_pc_plus_enable`)
* the JCN TEST pin is live in the netlist; the oracle hard-wires it to 0 (`observed_jcn_test_pin_is_live_in_the_netlist`)
* the kit stack contains 3 dead cells (`observed_kit_stack_contains_a_few_dead_cells`)
* an accepted instance name is emitted verbatim (`hostile_input.rs`)
* an empty bus is an error (`hostile_input.rs`)

## Quality gates

| gate | result |
|---|---|
| `cargo test --release -p ingot4-netlist` | 96 tests (94 integration + 2 doctests), all pass (about 1 minute) |
| hostile tests in **debug** (overflow checks on) | 26 tests, all pass (`hostile_top` takes about a minute in debug) |
| `cargo clippy --all-targets -- -D warnings` | clean |
| `cargo fmt --check` | clean |
| `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` | clean |
| analyzer `--dir .`, `--check-module`, `--verify-cert` | PASS (see above) |
| line coverage, six blocks (`src/*`, llvm-cov) | 99.32 % (582 / 586 lines) |
| branch coverage, six blocks (llvm-cov branch method) | 98.75 % (79 / 80 branches) |
| line coverage, top level (`src/top.rs`, `src/topsim.rs`) | 100 % (346 / 346 lines) |
| branch coverage, top level | 87.5 % (21 / 24 branches): the three not reached are defensive arms added by the security review: the two bus-length checks in `top()`, which cannot fire while the builder is ok, and one uncovered arm of `TopCpu::new`'s width check.  Crate-wide, with the six blocks: 96.2 % (100 / 104) |

All coverage figures exceed the 95 % floor.  The oracle checks are heavy, so
BUILD runs them in release.

### Measuring branch coverage

```sh
export RUSTC_BOOTSTRAP=1 CARGO_TARGET_DIR=/tmp/i4-cov
export CARGO_PROFILE_DEV_OPT_LEVEL=1   # the oracle crate simulates every flop: keep debug runs bearable
export RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"
export LLVM_PROFILE_FILE=/tmp/i4-cov/prof/%p-%m.profraw
cargo test -p ingot4-netlist
llvm-profdata merge -sparse /tmp/i4-cov/prof/*.profraw -o /tmp/i4-cov/all.profdata
llvm-cov report --show-branch-summary --instr-profile=/tmp/i4-cov/all.profdata \
  $(for f in /tmp/i4-cov/debug/deps/*; do
      [ -x "$f" ] && [ -f "$f" ] && [ "${f##*.}" != d ] && echo -object $f; done) \
  --sources src/acc.rs src/alu.rs src/decoder.rs src/pc.rs src/regs.rs src/stack.rs
```

Measured result (merged over every test binary, `--sources` the six `src` blocks):

```text
Filename      Lines  Missed  Cover     Branches  Missed  Cover
acc.rs           60       1  98.33%           6       0  100.00%
alu.rs          107       0 100.00%          28       1   96.43%
decoder.rs      176       0 100.00%          14       0  100.00%
pc.rs            86       0 100.00%          18       0  100.00%
regs.rs          69       3  95.65%           0       0       -
stack.rs         88       0 100.00%          14       0  100.00%
TOTAL           586       4  99.32%          80       1   98.75%
```

(`lib.rs` is re-exports only.  The few missed lines are the defensive
error-return arms of the builder wrappers.)  The top-level files are measured the same way with
`--test test_top --test hostile_top` and `--sources src/top.rs src/topsim.rs`
(their region coverage is 94.8 %: the uncovered regions are the `?` error arms
of simulator calls that cannot fail on a netlist that constructed).  Note that
`llvm-profdata` must come
from the same LLVM as `rustc` (`rustup component add llvm-tools`), otherwise the
profile format versions disagree.

## Testing

```text
cargo test --release -p ingot4-netlist          # everything (the oracle crate is slow in debug)
cargo test -p ingot4-netlist --test hostile_input --test hostile_resource --test hostile_fuzz   # debug: overflow checks on
cargo run -p ingot4-netlist --example cell_counts   # the table above
```

| file | what it checks |
|---|---|
| `tests/test_alu.rs` | ALU exhaustive over `op x a x b x cy` vs the oracle CPU, inline and module |
| `tests/test_decoder.rs` | decoder, all 256 bytes x 2 phases; 21 opcodes; oracle disagreements; `jcn_taken` |
| `tests/test_seq.rs` | acc+cy, regfile, PC (W = 8, 12), stack (W = 8, 12): 10 000 cycles x 64 lanes each vs the oracle; wrap and nested-call directed tests |
| `tests/test_sabotage.rs` | one-cell mutations (every cell of ALU, decoder, PC, stack) must be caught |
| `tests/test_integration.rs` | the original mini-core of all six blocks vs `intel4004-simulator` on hand-assembled and random programs |
| `tests/test_top.rs` | `build_top` / `TopCpu`: G1-G7, G5e, U1 lock-step at W = 8 and 12, call-depth wrap, hierarchy == flat, HALTED, reset, peek, counts |
| `tests/hostile_top.rs` | hostile ROMs: bounded termination, no panic, lock-step where the oracle defines the behaviour |
| `tests/observed.rs` | the `OBSERVED:` behaviours |
| `tests/hostile_*.rs` | attack tests (input, resource, fuzz) |

