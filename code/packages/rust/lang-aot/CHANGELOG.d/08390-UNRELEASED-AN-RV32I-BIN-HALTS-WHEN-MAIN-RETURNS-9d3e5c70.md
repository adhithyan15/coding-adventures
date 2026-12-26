## Unreleased — an RV32I `.bin` halts when `main` returns

It used to return to address 0, where `main` was, and run again (#23054). The
image now starts with `riscv-backend`'s 24-byte entry stub, so the pin for
Twig `42` grows from 12 to 36 bytes. The last 12 are unchanged.
