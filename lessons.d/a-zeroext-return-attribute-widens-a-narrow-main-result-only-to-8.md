---
category: Compiler / VM / language pipeline
---

# A zeroext return attribute widens a narrow main result only to 8 bits off Darwin

**What went wrong.** Nib's `true` literal (#21479) let
`fn main() -> bool { return true; }` compile for the first time. `iir-to-llvm`
declared it `define i1 @main()`, and clang turned `ret i1 true` into
`movb $1, %al`. The x86-64 calling conventions leave the upper bits of a narrow
result undefined, and the C start-up code passes `main`'s whole 32-bit `int` to
`exit`. Linux exit statuses keep only the low 8 bits, so the conformance ledger
regenerated on Linux recorded `pass`. The Windows CI job reads all 32 bits
through `GetExitCodeProcess`, and it reported `want 1, got -194659583`.

The first fix declared the entry `define zeroext i1 @main()`. It also passed on
Linux and failed again on Windows (`got 1827912449`): off Darwin, LLVM's x86
back end widens a `zeroext`/`signext` return only to **8 bits**
(`X86TargetLowering::getTypeForExtReturn`), so the code was still
`movb $1, %al`. The fix had been reasoned about, not looked at.

**Fix.** A narrow C entry's body is emitted as an internal
`@__iir_c_entry_main`, and the exported `main` is an `i32` wrapper that calls it
and widens with an explicit `zext`/`sext` in IR. A test compiles the module with
`llc -mtriple=x86_64-pc-windows-msvc` and asserts the exported `main` contains
`movzbl`/`movzwl`/`movsbl`.

**Next time.** When a fix is about generated machine code, check the machine
code: `llc -mtriple=x86_64-pc-windows-msvc -o - a.ll` takes seconds and would
have shown `movb $1, %al` before the first push. A green Linux exit-code check
says nothing about the upper 24 bits.
