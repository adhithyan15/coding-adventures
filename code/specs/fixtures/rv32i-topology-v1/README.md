# RV32I pipeline topology input, version 1

`input.json` defines one bounded RV32I program and two Core stage layouts:

- `register-only-four-stage`: IF/ID/EX/WB
- `classic-five-stage`: IF/ID/EX/MEM/WB

The guest words are `addi x1,x0,7`, `addi x2,x0,11`, exact `ecall`, then four
`addi x0,x0,0` padding words so every fetch through the five-stage halt cycle
is valid. The padding is younger than ECALL and must not retire. Initial
registers and RAM are zero; the program is loaded at address 0. The expected
final RAM image is the program bytes followed by 36 zero bytes. Final register
state and topology-specific cycle counts are part of the input contract; the
sequential architectural result should also be checked with each language's
native RV32I simulator.

This is input and expected-state evidence only. No native Core adapter or
replay trace is included yet, and no Go trace is a cross-language oracle. The
fixture does not exercise data memory, hazards, branches, precise faults,
store retirement, or variable D-MEM latency.
