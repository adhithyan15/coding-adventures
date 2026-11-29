# HWEB18 Haskell SAT evidence

Run `python3 verification/sat_address_octet.py` from this package directory.
The checker reads `src/HistoricalWeb.hs`, requires the **encoder's** address
guard to retain its source shape, and extracts the two rejection bounds. It
bit-blasts the resulting unsigned 8-bit interval and compares it with an
independent disjunction of all accepted octets. It also authenticates the
`findBad` Unicode guard and compares its 21-bit interval with a separately
encoded prefix check over GHC `Char` ordinals from U+0000 through U+10FFFF.
GHC `Char` can represent surrogate code points (for example, `chr 0xd800`),
so the source guard is reachable. The Go SAT bridge is
`code/packages/python/historical-web/verification/go_sat`; set `HWEB_GO` to the
pinned Go executable when it is not on `PATH`.

Expected results are SAT for existence of a legal octet, UNSAT for a
classification mismatch, and SAT when either endpoint guard is removed at the
adjacent excluded octet. For Unicode, the interval and prefix predicates have
no mismatch in the bounded ordinal domain; U+E000 remains accepted, `chr 0xd800`
is rejected by the source guard, and widening either endpoint rejects U+D7FF or
U+E000. These claims cover only the encoder's address-byte classifier and the
surrogate guard's bounded ordinal arithmetic.
They do not prove request framing, request parsing, or the package as a whole.

## Optional Python parity audit

From the package directory, run:

```sh
python3 verification/parity_audit.py
```

The audit compiles `verification/ParityAdapter.hs` once with pinned GHC 9.4.8
into a temporary directory and feeds one persistent worker 14 shared HWEB00
documents plus 5,000 deterministic generated inputs (seed `0x48454218`). It
compares every node and attribute in the flat Haskell arena with a tree built
independently by the Python reference parser. The expected receipt is
`matched=5014`; this optional audit is not part of BUILD and adds no package
dependencies.
