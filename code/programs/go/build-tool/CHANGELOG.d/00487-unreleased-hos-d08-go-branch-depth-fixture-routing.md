## Unreleased — route the RV32I branch-depth fixture to Go

- Select `go/riscv-simulator` when the canonical D08 input or its external Go replay adapter changes, and include only those two files in the package cache inputs.
- Preserve existing D05 and D-MEM fixture routes and run the D08 replay from both Go build fronts.
