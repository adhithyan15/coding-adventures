# LANG100 — BEAM remainder by zero raises `Trap.DivZero`

## Contract

For an integer IIR `mod` instruction whose divisor evaluates to zero, the BEAM
backend raises the registered `Trap.DivZero` before invoking `erlang:rem/2`.
This applies to literal and runtime divisors. A non-integer operand keeps the
existing Erlang `rem/2` behavior, including its `badarith` error; this change
does not broaden the IIR operation's accepted operand domain.

For a nonzero integer divisor, truncating remainder is unchanged: the result
has the sign of the dividend (`-17 remainder 5 == -2` and
`17 remainder -5 == 2`). Floor modulo remains a separate operation with its
existing semantics.

## Validation

The direct lowering test checks that runtime type checks and the zero-divisor
trap precede the `erlang:rem/2` BIF; its opcode model also checks integer zero,
signed nonzero values, and generic errors for a non-integer in either operand
position. The source gate compiles each ordinary Twig case once and passes the
same canonical IIR to BEAM. It covers literal and runtime zero divisors and
signed nonzero controls. Two valid mixed-numeric IIR controls run under real
Erlang to confirm that a non-integer in either operand position still reports
`badarith`. Zero cases pass only when the runner reports exactly
`Trap.DivZero`, with empty stdout, normal wrapper status, and no signal. Generic
`badarith` for integer zero, arbitrary crashes, load failures, and setup
failures are not passing observations.

## Scope

This change only defines BEAM lowering for integer IIR `mod`. It does not
change floor modulo, division overflow, arbitrary Erlang `rem/2` calls, or
remainder behavior on other backends.
