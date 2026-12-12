# Intel 4004 instruction encoder

## Purpose

`intel4004-encoder` is the pure encoding layer for the Intel 4004 instruction
subset consumed by `intel4004-backend`. It knows opcode layout and machine
register numbering; it does not know IIR, CIR, or Nib types.

## Register addition encoding

`ADD Rn` adds the selected four-bit general register to the accumulator and
the current carry flag, then stores the low four sum bits in the accumulator.
Its one-byte encoding is `1000 nnnn`, or `0x80 | (n & 0x0f)`. The encoder
exposes `ADD_OPCODE = 0x80` and `encode_add(register: u8) -> u8`. As with
`encode_ld` and `encode_xch`, register selection uses the low four bits; all
`u8` inputs are accepted and high bits are masked. Callers that need to reject
invalid virtual/physical register indices must validate before encoding.

`CLC` clears the carry flag and has the fixed one-byte encoding `0xf1`. The
encoder exposes `encode_clc() -> u8`. It accepts no input.

The regression pins the full legal range R0 through R15 (`0x80` through
`0x8f`), the masking behavior for out-of-range byte values, and the fixed CLC
encoding. These are ISA encoding helpers only; typed arithmetic semantics and
register allocation live in `intel4004-backend`.

## Nib `u4` backend slice

The backend emits `CLC; ADD Rn` to lower typed `add_u4`. Clearing carry before
each addition prevents the 4004's carry-in feature from changing Nib's
operator semantics after an overflowing earlier add. Nib's visible result is
modulo 16. Hardware carry may be set by overflow as an architectural side
effect, but it does not widen or saturate the Nib result. `add_u8` and all
other typed arithmetic remain outside this slice. Wide immediate values
continue to be rejected by the backend instead of being accepted through
encoder masking.
