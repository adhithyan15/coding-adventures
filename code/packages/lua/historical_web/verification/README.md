# HWEB15 printable address byte proof

Run this bounded SAT miter from the repository root:

```sh
python3 code/packages/lua/historical_web/verification/sat_printable_ascii.py
```

The scripts use `go` from `PATH` by default. Set `HWEB_GO` to the repository's
pinned Go binary when it is not available under that name, for example
`HWEB_GO=/path/to/repo-pinned/go/bin/go`.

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

## Complete-sequence UTF-8 scalar checks

Run the second miter from the repository root:

```sh
python3 code/packages/lua/historical_web/verification/sat_utf8_scalar.py
```

[`sat_utf8_scalar.py`](sat_utf8_scalar.py) models each width branch in
`validate_utf8` from
[`../src/coding_adventures/historical_web/init.lua`](../src/coding_adventures/historical_web/init.lua).
For each width 1 through 4, the source side encodes the lead-byte and
continuation ranges, including the conditional E0, ED, F0, and F4 second-byte
restrictions. The canonical side independently applies UTF-8 prefix masks,
reassembles the payload bits into a zero-extended 21-bit scalar, then constrains
that scalar to the width's canonical range while excluding surrogates and
values above U+10FFFF. Each width has a legal SAT witness and a source-versus-
canonical mismatch query that is UNSAT.

Four guard-removal controls are SAT: removing E0's lower restriction accepts
`E0 80 80`; removing ED's upper restriction accepts `ED A0 80`; removing F0's
lower restriction accepts `F0 80 80 80`; removing F4's upper restriction
accepts `F4 90 80 80` (U+110000).

These are single, complete sequences with a fixed width. The models do not
cover truncated sequences, malformed-byte stream progression, sequence
concatenation, or the validator's reported error offsets. Runtime tests and the
separate assurance sweep cover those behaviors. They also do not prove Lua's
`string.byte` or integer implementation.
