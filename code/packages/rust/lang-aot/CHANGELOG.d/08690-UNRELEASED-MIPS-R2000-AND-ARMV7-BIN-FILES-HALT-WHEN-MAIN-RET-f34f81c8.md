## Unreleased — MIPS R2000 and ARMv7 `.bin` files halt when `main` returns

Both returned through a link register that is 0 at reset, which restarted
`main`. They now end with the simulator's halt (`SYSCALL`, `SWI 0`) (#23041).
The ARMv7 pin for Twig `42` changes to `2A 00 A0 E3 00 00 00 EF`.
