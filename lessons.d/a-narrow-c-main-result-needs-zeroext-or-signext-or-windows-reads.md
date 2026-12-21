---
category: Compiler / VM / language pipeline
---

# A narrow C main result needs zeroext or signext, or Windows reads the garbage upper bits

**What went wrong.** Nib's `true` literal (#21479) let
`fn main() -> bool { return true; }` compile for the first time. `iir-to-llvm`
declared it `define i1 @main()`, and clang turned `ret i1 true` into
`movb $1, %al`. The x86-64 calling conventions leave the upper bits of a narrow
result undefined. The C start-up code passes `main`'s whole 32-bit `int` to
`exit`. Linux exit statuses keep only the low 8 bits, so the conformance ledger
regenerated on Linux recorded `pass`. The Windows CI job reads all 32 bits
through `GetExitCodeProcess`, and it reported `want 1, got -194659583`
(`0xF465C801`: the low byte was right).

**Fix.** The program's C entry `main`, and only that function, is declared
`zeroext` when it returns `bool` or an unsigned narrow type, or `signext` when
it returns a signed narrow type. The callee then extends the value itself:
`movzbl %al, %eax`. To check this locally, run
`clang -target x86_64-pc-windows-msvc -S` on the `.ll`.

**Next time.** A green Linux exit-code check says nothing about the upper 24
bits. When a backend returns anything narrower than a C `int` from `main`, look
at the generated assembly for a widening move, or test on a host that reports
all 32 bits.
