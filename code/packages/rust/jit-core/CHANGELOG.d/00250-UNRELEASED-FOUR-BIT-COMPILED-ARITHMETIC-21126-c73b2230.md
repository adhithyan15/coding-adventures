## Unreleased — four-bit compiled arithmetic (#21126)

- Admit Nib's `u4` result hints through JIT specialization and mask compiled
  arithmetic to four bits. Function-signature admission is unchanged.
- Enumerate all nibble pairs for compiled add/subtract/multiply masking, and
  require source-based Nib wrapping/saturating and Oct byte-width canaries to
  execute the compiled cache rather than interpreter fallback.

