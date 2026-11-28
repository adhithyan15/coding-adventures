# RISC-V Core Adapter

This package connects a narrow RV32I subset to the existing generic
five-stage `Core`. It uses the repository's real RISC-V decoder and executor
for `addi`, `sw`, `lw`, `beq`, and zero-vector `ecall` termination. The
adapter opts into operand-indexed forwarding; Core remains responsible for
stage movement, load-use stalls, branch flushing, MEM stores/loads, and WB
register commits.

The phase-one evidence is the external `go-riscv-d05-v1` input adapter. It
checks the exact input SHA, then compares the live staged run with the
independent sequential TypeScript `RiscVSimulator`. The shared Go trace is
not used as an execution input or a cycle-level TypeScript oracle.

This is not a complete RV32I Core decoder. Byte/halfword and unaligned
memory operations, other instructions, MMIO, faults, traps, interrupts,
precise exceptions, and OS boot are unsupported. Instructions outside the
loaded text image are zero-filled fetch padding; unsupported words inside
the image raise an error.

Run `bash BUILD` from this package directory.
