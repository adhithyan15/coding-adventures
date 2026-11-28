# HWEB14 Perl Unicode scalar admission

Run from the repository root with the pinned tools:

```sh
HWEB_GO=/path/to/pinned/go/bin/go \
  /path/to/pinned/python3 \
  code/packages/perl/historical-web/verification/sat_unicode_scalar.py
```

The model follows `_validate_unicode` in
[`../lib/CodingAdventures/HistoricalWeb.pm`](../lib/CodingAdventures/HistoricalWeb.pm).
After `utf8::valid($source)` succeeds, the source scans one Perl character per
`/([\s\S])/g` match and computes `ord($1)`, incrementing a character offset.
For that integer, it rejects `0xD800..0xDFFF` and values above `0x10FFFF`.
Only after validation does the parser UTF-8 encode its private source copy;
that later byte-scanner conversion is outside this model.

The CNF compares that predicate with an independently expressed canonical
partition, `[0..0xD7FF] ∪ [0xE000..0x10FFFF]`. It runs over both 32-bit and
64-bit unsigned ordinal domains. Each width contains every Unicode scalar and
values above U+10FFFF for nonvacuous weakened-guard controls. The canonical
upper-bound comparison is encoded independently of the source-side comparison.
At each width, the source/canonical mismatch query is UNSAT, a legal scalar
query is SAT, and removing either the U+10FFFF upper bound or the surrogate
exclusion admits a SAT invalid-scalar witness.

The model assumes a valid Perl scalar for which `utf8::valid` succeeds and the
character scan plus `ord` expose an exact nonnegative integer in the modeled
domain. These finite domains include all Unicode scalars and their invalid
witnesses. They are abstract unsigned bit-vectors, not claims about Perl SV or
IV representation; the 64-bit domain overapproximates Perl values above the
locally demonstrated `ord` range through U+FFFFFFFF. The model does not prove
storage validation, character decoding, values beyond 64 bits, or full parser
behavior. The public checks in
[`../t/00-assurance.t`](../t/00-assurance.t) exercise flagged and unflagged
semantics. Outside coverage mode, they replay every Unicode scalar through
U+10FFFF; they also reject all 2,048 surrogate code points, reject U+110000,
and accept unflagged U+00FF with character-index diagnostics where applicable.
