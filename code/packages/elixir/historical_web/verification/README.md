# HWEB16 bounded HTTP proofs

From the repository root, run either bounded SAT miter:

```sh
python3 code/packages/elixir/historical_web/verification/sat_printable_ascii.py
python3 code/packages/elixir/historical_web/verification/sat_http09_span.py
```

Both scripts use `go` from `PATH` by default. If it is not on `PATH`, set
`HWEB_GO` to the repository-pinned Go executable supplied by the development
environment. `HWEB_GO` can also select another compatible Go executable.

[`CodingAdventures.HistoricalWeb.encode_http09_request/1`](../lib/coding_adventures/historical_web.ex)
accepts address bytes
from `0x21` through `0x7e` inclusive. `sat_printable_ascii.py` gives one byte
exactly eight Boolean bits and encodes the two unsigned comparisons with
Tseitin gates. Its independent classifier is a disjunction of exact equality
tests for all 94 allowed octets. A legal byte is SAT, disagreement is UNSAT,
and deleting either bound admits the adjacent excluded witness (`0x20` or
`0x7f`).

`sat_http09_span.py` models the actual extraction in
[`parse_http09_request/1`](../lib/coding_adventures/historical_web.ex): with
bounded wire length `L` and terminator width `t`
(LF is 1, CRLF is 2), the source computes `n = L - 4 - t`, rejects `n <= 0`,
then extracts `binary_part(wire, 4, n)`. It covers every length in both 8-bit
and 64-bit abstract domains. The independent safe-span predicate says the
extraction is nonempty and ends at `L - t`, strictly before the wire end, so it
excludes the terminator. A legal guarded span is SAT and disagreement is UNSAT
in each domain.
Removing the positive-length guard admits the concrete empty target `GET `
followed by LF (`L=5`, `n=0`), SAT. This is a semantic counterexample to
nonempty parsing, not an out-of-bounds counterexample.

These are finite Boolean proofs of the stated predicates and bounded length
arithmetic. They do not prove Elixir binaries, UTF-8 validation, OTP functions,
HTTP prefix/terminator byte comparisons, HTML parsing, or the complete
package. The 64-bit domain is an abstract upper bound, not a claim about BEAM
allocation limits. Read these models with the source clauses and run the
package's public API assurance suite separately.

For the public API runtime checks, run the package gates from its directory:

```sh
cd code/packages/elixir/historical_web
sh BUILD
mix test --cover
```

The runtime suite exercises the public encoder/parser and its exhaustive
bounded frame and byte cases; see the package `VERIFICATION.md` receipt for
the exact case counts and limits.

The solver bridge is the repository's Go CDCL implementation at
`code/packages/python/historical-web/verification/go_sat`. `HWEB_GO` may name
any compatible Go executable; the command above uses the pinned repository
binary. The Python script uses only the standard library and can be run with
normal Python or `python3 -O`.
