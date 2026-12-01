# HOS-D08 — RV32I branch recovery across pipeline depth

## Goal and sequence

HOS-D08 defines a small, portable RV32I conformance case for a taken branch
whose execute slot is deeper than the classic five-stage pipeline. It extends
the branch-free topology comparison in HOS-D07; D07 remains a distinct release
prerequisite and its input and expected behavior are unchanged. This document
and fixture do not implement a Core change or expand D07.

The question is specific: when a branch resolves in EX, how many younger
pipeline slots must be invalidated, and can a deeper fetch path still fetch
only one instruction per cycle? The fixture compares two single-issue
configurations of the same core and program:

1. `IF → ID → EX → MEM → WB` (EX index 2)
2. `IF → IFBUF → ID → EX → MEM → WB` (EX index 3)

`IFBUF` is a one-slot pass-through buffer in the fetch path. It does not add a
fetch port, a second fetch per cycle, or an issue lane. Both configurations
have `execution_width = 1`, static not-taken prediction, hazard detection on,
and forwarding off. This is a pipeline-depth experiment only; the fixture
contains no data dependency or structural resource conflict.

## Branch-recovery contract

A taken branch predicted not taken is resolved after its instruction has
executed in EX. At the next step's hazard-arbitration boundary, its actual
branch result and target are available. Let `e` be the zero-based EX stage
index. The branch recovery transition must:

- invalidate every younger dynamic instruction currently resident in a stage
  before EX (indices `0` through `e - 1`), exactly once;
- retain and advance the resolving branch and any older in-flight work at EX
  and later stages; do not replay or retire any token twice;
- redirect the next fetch to the resolved target and fetch the target into the
  first IF slot in the recovery cycle;
- prevent squashed instructions from changing any architectural register or
  memory byte, including a store that would otherwise reach MEM;
- count this as one redirect/flush cycle, distinct from the number of invalidated
  slots; and
- preserve one fetch per active cycle. Any additional `fetch`-category stage is
  pass-through and receives the preceding IF token.

For a single-issue in-order front end, the number of younger occupied slots
before EX is `e`. A classic EX at index 2 has two such slots; EX at index 3 has
three. A fixed two-slot flush is therefore not sufficient for the latter
configuration. Flush depth counts invalidated front slots, not elapsed flush
cycles. Bubbles used at the boundary are not additional dynamic instructions.

The fixture's branch is at the entry PC, so no older instruction precedes it.
It directly checks that the branch itself remains eligible to retire; the
rule for preserving older instructions is normative but not independently
exercised by this entry-branch case. A later extension can add a prefixed
branch to exercise an older MEM/WB token without changing this fixture.

## Cycle convention

Cycles start at 1. The instruction in WB retires at the end of the cycle shown
in the snapshot. A fetched instruction enters IF during that cycle. The branch
executes when it first enters EX; the following step observes its result,
performs recovery, and fetches the target in the same cycle. `ECALL` at PC 20
halts when it reaches WB. Padding words after it may be fetched but do not
retire. PC 40 is explicitly loaded as a NOP because the deep topology fetches
that address in its halt cycle; it is not left to zero-filled RAM.

The input's topology records give the exact expected IF sequence and
retirement cycles. With no stalls, a token first fetched at cycle `F` in an
`N`-stage pipeline retires at `F + N - 1`. Thus the branch fetched at cycle 1
retires at cycle 5 or 6; the recovery cycle fetches PC 16 at cycle 4 or 5, so
the target retires at cycle 8 or 10; ECALL is fetched on the next cycle and
retires at cycle 9 or 11. Derived from that step arithmetic:

| Topology | Branch first in EX | Recovery/fetch target | Retired PCs at cycles | Total cycles |
| --- | ---: | ---: | --- | ---: |
| Classic five-stage | 3 | 4 | `[0,16,20]` at `[5,8,9]` | 9 |
| Six-stage with IFBUF | 4 | 5 | `[0,16,20]` at `[6,10,11]` | 11 |

Each topology has one flush cycle and zero stalls. The extra pass-through
slot delays the branch, target, and halt by one cycle relative to the classic
pipeline. It does not increase the number of instructions fetched per cycle.

## Canonical input and architecture oracle

The canonical case is
[`fixtures/rv32i-branch-depth-v1/input.json`](fixtures/rv32i-branch-depth-v1/input.json);
its strict JSON shape is
[`fixtures/rv32i-branch-depth-v1/schema.json`](fixtures/rv32i-branch-depth-v1/schema.json).
The file contains one program and initial architectural image plus exact
expected observations for both topologies. Schema validation is necessary but
not sufficient: consumers also validate the cross-field relationships below.

| PC | RV32I word | Instruction | Role |
| ---: | ---: | --- | --- |
| 0 | `0x00000863` | `beq x0,x0,+16` | taken branch; target PC 16 |
| 4 | `0x04002023` | `sw x0,64(x0)` | dangerous wrong-path memory write |
| 8 | `0x06300093` | `addi x1,x0,99` | wrong-path register write |
| 12 | `0x05800113` | `addi x2,x0,88` | wrong-path register write |
| 16 | `0x00700193` | `addi x3,x0,7` | target instruction |
| 20 | `0x00000073` | `ecall` | halt |
| 24–40 | `0x00000013` | `addi x0,x0,0` | fetch padding |

Words are stored little-endian in guest memory. The 256-byte initial RAM image
is complete: program bytes occupy `[0,44)`, bytes `[44,64)` are zero, address
64 contains marker word `0x11223344` (`44 33 22 11` in RAM), and the remainder
is zero. All 32 initial registers are zero and x0 remains hardwired to zero.

Independent RV32I arithmetic gives the architecture oracle without running a
pipeline: `x0 == x0` makes the branch taken, so sequential execution visits
PCs `[0,16,20]`; the target sets x3 to 7, and ECALL halts. No store executes.
The expected final register image is x3=7 with all other registers zero. The
expected full 256-byte RAM image is byte-for-byte identical to the initial
image, and there are no architectural store receipts. A wrong-path store that
writes zero to address 64 would instead destroy the nonzero marker, making a
squash failure visible in the complete memory comparison.

For the classic configuration, PCs 4 and 8 have been fetched when the branch
is recovered; both front slots are invalidated. PC 12 has not yet been fetched.
For the six-stage configuration, PCs 4, 8, and 12 occupy ID, IFBUF, and IF
respectively; all three are invalidated. The target is fetched at PC 16 in the
same recovery cycle. `expected_if_fetch_pcs` lists one IF fetch per cycle;
`expected_ifbuf_forwarded_pcs` shows that IFBUF carries the previous IF token
and is empty for the recovery bubble.

Consumers must check that instruction words agree with the little-endian
program byte string; the program byte string agrees with the prefix of the
initial RAM image; the marker agrees with its byte position; stage order and
categories match the named topology; EX index matches the stage list; the
flush count equals EX index; the expected wrong-path PCs are exactly the
fetched PCs before the recovery point; target fetch occurs on the recovery
cycle; retirement cycles are ordered and match the PC list; and final RAM has
the declared full length. These relations are intentionally cross-checked in
an adapter rather than implied by the JSON Schema alone.

## Non-goals and limits

This fixture does not define arbitrary pipeline topologies, multi-issue or
superscalar behavior, predictor training, branch target buffers, branch
penalties for other resolution stages, resource-unit topology, memory timing,
precise faults, caches, MMIO, interrupts, privileged execution, or OS boot.
It does not claim that adding stages creates new fetch or execute hardware.
The exact input covers a forward, always-taken BEQ with no older prefix; all
instruction and store addresses are aligned. Guest memory is flat RAM, with
no host-facing I/O.

## Separate implementation observation (non-normative)

A scratch execution against Go Core/Pipeline at source worktree revision
`dca604cc241ea9f062b38a8049cc2e46041080e0` confirmed the canonical state and
cycle expectations under an experimental branch-only flush override. With the
current default callback, the classic five-stage topology produced the
expected path. In the six-stage topology its hard-coded two-slot response
left PC 4 in ID; that SW reached MEM in cycle 6, wrote RAM[64] from the
marker to zero, and retired at WB in cycle 7. An explicit callback returning `FlushCount = 3` removed PCs 4/8/12 and
matched the expected architecture. This is diagnostic evidence, not a change
to the fixture's normative output, and the override bypassed the Core hazard
unit in a program with no other hazards. The scratch source and output hashes
are recorded in the fixture README for provenance.
