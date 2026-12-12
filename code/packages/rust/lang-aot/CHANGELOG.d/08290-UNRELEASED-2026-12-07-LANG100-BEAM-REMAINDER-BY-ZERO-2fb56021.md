## Unreleased - 2026-12-07 - LANG100 BEAM remainder by zero

The ignored `lang_matrix` source gate now compiles each ordinary Twig case once
and executes that canonical IIR through BEAM. It checks the exact
`Trap.DivZero` result for literal and runtime integer-zero divisors, preserves
signed truncating remainder behavior, and verifies with valid mixed-numeric IIR
that a non-integer operand in either position still produces Erlang `badarith`.
