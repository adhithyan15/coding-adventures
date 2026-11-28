# HWEB15 printable address byte proof

Run this bounded SAT miter from the repository root with the pinned Go toolchain:

```sh
HWEB_GO=/workspace/.coding-adventures-tools/go/bin/go \
  python3 code/packages/lua/historical_web/verification/sat_printable_ascii.py
```

The source-side model is the `is_printable_ascii(byte)` guard in
[`../src/coding_adventures/historical_web/init.lua`](../src/coding_adventures/historical_web/init.lua): it accepts a Lua integer byte when
`byte >= 0x21 and byte <= 0x7e`. The model gives `byte` exactly eight Boolean
bits, so its domain is all 256 octet values. It encodes the two unsigned
comparisons with a most-significant-value recurrence represented as Tseitin
gates. Independently, it builds the canonical accepted set by OR-ing equality
tests for each octet from `0x21` through `0x7e`, then asks SAT for a differing
result. The mismatch query is UNSAT.

The legal-source query is SAT. Two negative controls remove one comparison at
a time and pin the adjacent excluded octet: removing the lower bound admits
`0x20`, and removing the upper bound admits `0x7f`; both are SAT. These show
that each guard excludes a concrete counterexample.

This proves only the bounded Boolean claim for the stated interval predicate
over an 8-bit octet domain. It does not prove Lua's integer or string library,
the byte-to-integer extraction, encoder framing, or the rest of HWEB15.
