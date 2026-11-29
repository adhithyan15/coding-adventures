# HOS-D07 — bounded RV32I pipeline topology comparison

## Purpose

Define a small executable comparison of two valid Core stage layouts using
the same bounded RV32I register-only program. The cases distinguish a
four-stage `IF/ID/EX/WB` Core from the classic five-stage
`IF/ID/EX/MEM/WB` Core by their actual fill and retirement cycles while
checking that both produce the same architectural register state.

This is a synthetic teaching comparison of the repository's generic
cycle-per-stage pipeline model. It does not claim historical timing, physical
clock frequency, cache timing, a complete CPU model, OS execution, or a
generalized pipeline-latency model.

## Scope and compatibility

The existing generic `PipelineConfig` APIs accept an ordered scalar stage
list with at least two uniquely named stages, including a fetch stage and a
writeback stage. They do not require a memory stage. The four-stage case uses
that existing configuration seam and has no data-memory callback. The
five-stage case uses the existing classic layout.

Both topologies run the same exact RV32I bytes. The program contains only two
independent `ADDI` instructions followed by exact `ECALL`, then four inert
`ADDI x0,x0,0` words as fetch padding. The nonzero operations both read x0 and
write different registers. There are no register dependencies, branches,
loads, stores, CSR operations, or device accesses. Padding is present only so
the five-stage Core can fetch valid words through the cycle in which ECALL
retires; younger padding instructions must not retire after the halt.

The fixture is intentionally separate from `go-riscv-d05-v1` and
`go-riscv-dmem-ready-v1`. It does not change their bytes, traces, precise
fault/store behavior, or the order in which those existing work items are
validated.

## Program and initial state

Program words are stored little-endian in the fixture:

| PC | Word | Instruction | Purpose |
| ---: | ---: | --- | --- |
| 0 | `0x00700093` | `addi x1,x0,7` | Write x1 |
| 4 | `0x00b00113` | `addi x2,x0,11` | Write x2 independently |
| 8 | `0x00000073` | `ecall` | Stop when it reaches WB |
| 12 | `0x00000013` | `addi x0,x0,0` | Safe younger fetch padding |
| 16 | `0x00000013` | `addi x0,x0,0` | Safe younger fetch padding |
| 20 | `0x00000013` | `addi x0,x0,0` | Safe younger fetch padding |
| 24 | `0x00000013` | `addi x0,x0,0` | Safe younger fetch padding |

Each run starts at PC 0 with 32 zeroed 32-bit registers and 64 zeroed bytes of
RAM, then loads the complete program image at address 0. x0 is hardwired to
zero. The expected post-load and final RAM image is the 28 program bytes
followed by 36 zero bytes. `ECALL` uses the existing halt-on-ECALL convention
with no trap handler installed. The run ends when that instruction reaches
WB; the younger padding instructions do not retire.

## Topologies and cycle convention

Each stage slot advances by one position per `Core.Step`. The first fetch is
cycle 1. There are no stalls or redirects in this program, so a program with
three retiring instructions in an N-stage pipeline retires them on cycles
`N`, `N+1`, and `N+2`.

| Case | Ordered stages | Retired PCs | Retirement cycles | Total cycles |
| --- | --- | --- | --- | ---: |
| `register-only-four-stage` | `IF/ID/EX/WB` | `[0,4,8]` | `[4,5,6]` | 6 |
| `classic-five-stage` | `IF/ID/EX/MEM/WB` | `[0,4,8]` | `[5,6,7]` | 7 |

Both cases use execution width one, unique stage names, fetch and writeback
categories, and the same decoder and program bytes. The four-stage case has
no MEM stage and is only valid for this register-only program. It must not be
used to claim load/store support.

## Required evidence for future native adapters

For each topology, an adapter must execute the guest bytes through the native
Core and collect Core-produced snapshots or equivalent WB observations. It
must independently run the same guest through that language's sequential
RV32I simulator and compare the full architectural register state. It must
also assert:

- retired PCs are exactly `[0,4,8]` in order;
- x0 remains zero, x1 is 7, x2 is 11, and all other registers remain zero;
- final RAM equals the complete post-load image (program bytes followed by
  zero-filled data space) byte-for-byte;
- the observed total and per-instruction retirement cycles match the table;
- there are no data-memory requests, stalls, or flushes;
- no instruction after ECALL retires, despite the valid fetch padding.

The fixture is input and expected architectural state only. Expected cycle
values are independent assertions; adapters must not use expected snapshots
to drive execution. This spec and its fixture do not provide a portable
per-cycle trace, and no Go trace is a cross-language golden.

## Explicit exclusions

This comparison does not define stage splitting, variable stage latency,
forwarding, hazard behavior, branch prediction, D-MEM ready/wait, cache
effects, precise load faults, WB store commits, interrupts, privileged traps,
MMIO, or boot behavior. Existing precise load/store and D-MEM opt-ins remain
on their separately specified classic five-stage path.
