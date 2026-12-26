## Unreleased — #22950 — a function with parameters is interpreted

`BrainfuckCirJit::run` ignores its arguments, so it leaves
`Backend::binds_params` at `false` and `JITCore` no longer compiles a function
that has parameters. Brainfuck programs have none; this covers hand-built IIR.
