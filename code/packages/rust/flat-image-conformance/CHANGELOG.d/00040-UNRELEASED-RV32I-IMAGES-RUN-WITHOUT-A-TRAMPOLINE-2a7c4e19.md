## Unreleased — RV32I images run without a return trampoline

The RV32I tests load the image at address 0 with every register zero. Two new
ones watch a global: `main` writes it once and halts, with and without a
helper that returns to it (#23054).
