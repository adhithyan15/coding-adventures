# HWEB18 Haskell SAT evidence

Run `python3 verification/sat_address_octet.py` from this package directory.
The checker reads `src/HistoricalWeb.hs`, requires the address guard to retain
its source shape, and extracts the two rejection bounds. It bit-blasts the
resulting unsigned 8-bit interval and compares it with an independent disjunction
of all accepted octets. The Go SAT bridge is
`code/packages/python/historical-web/verification/go_sat`; set `HWEB_GO` to the
pinned Go executable when it is not on `PATH`.

Expected results are SAT for existence of a legal octet, UNSAT for a
classification mismatch, and SAT when either endpoint guard is removed at the
adjacent excluded octet. This is bounded evidence for the individual HTTP
address byte predicate. It does not verify nonempty-address handling, request
framing, parsing, or the package as a whole.
