# Bounded SAT evidence

`sat_http09.py` is an isolated proof harness for the narrow HTTP/0.9 request
contract. For address lengths 0, 1, and 2 it encodes each payload octet as
eight Boolean bits, asks the repository's Go CDCL solver whether admission can
coexist with a forbidden byte, and checks a deliberately weakened SAT control.
It then replays every octet payload in that bound through the public parser.

Run from this package directory:

```sh
PATH=/path/to/go-1.26/bin:$PATH PYTHONPATH=src \
  .venv/bin/python verification/sat_http09.py
```

The observed run reports 3 UNSAT SAT-model queries, a SAT negative control, and
131,586 parser cases (all 256^n payloads for n=0..2, both LF and CRLF). A final
CR before LF is explicitly accounted for because the parser consumes it as the
optional CRLF prefix. This is bounded model evidence and finite conformance,
not a DRAT certificate, production proof, or claim about later HTTP versions.

## HWEB06 paragraph / heading SAT slice

`sat_html2_paragraphs.py` asks the repository Go CDCL solver about a separate
strict structural subset. Its event alphabet is exactly `P`, `/P`, `H1`,
`/H1`, and `EOF`; each query is exactly four event slots, with EOF in slot 4.
The state is an explicit one-hot scope/depth value: root (depth 0), paragraph
(depth 1), heading (depth 1), nested P/H1 (depth 2), or nested P/P (depth 2).
A P start opens a paragraph; another P closes it and opens a distinct
paragraph; `/P` closes an open paragraph; H1 start closes P before opening H1;
H1 needs an explicit `/H1`; EOF closes P but rejects an open H1. Invalid
transitions are refused and accepted traces end at root.

The baseline has SAT legal traces (`P, H1, /H1, EOF` and `P, P, /P, EOF`)
and an UNSAT query for any depth-2 scope in the full bounded transition
relation. The repeated-P trace shows that the model permits distinct
paragraphs. Two negative controls remove the P-to-H1 close and the P-to-P
close; each returns SAT with the corresponding depth-2 nested-scope witness.
This isolates closure effects rather than baking a one-paragraph limit into the
representation.

Run it from the repository root with the pinned tools:

```sh
HWEB_GO=/path/to/pinned/go/bin/go \
  /path/to/pinned/python/bin/python3.13 \
  code/packages/python/historical-web/verification/sat_html2_paragraphs.py
```

The model deliberately omits text, whitespace, attributes, byte/character
scanning, and parser recovery. It is bounded transition-model evidence, not a
proof that the Rust or Python implementation is equivalent to the model. The
separate exhaustive replay of bounded inputs against the real parser is the
source-level conformance evidence for the Python source so far; no equivalent
exhaustive replay has yet been established for Rust.

## HWEB08 request-line boundary SAT slice

`sat_http10_request_line.py` uses the repository Go CDCL solver for a bounded
byte-level miter between HWEB08 and HWEB00. It gives each octet in the complete
request line eight Boolean variables, fixes the common GET prefix and
` SP HTTP/1.0 CRLF` suffix, and checks total target lengths 1, 2, and 3. The
target is `/` followed by zero to two ASCII letters, digits, `/`, `.`, `_`, or
`-`. The HWEB00 miter constrains the same wire coordinates `wire[4:-2]` as its
printable nonspace address. The internal H10 separator is an SP in that slice,
so no shared-wire acceptance assignment exists in the checked domain.

For every bounded target length, a legal HWEB08 line alone is SAT, strict
HWEB08/HWEB00 shared-wire acceptance is UNSAT, and the negative control that
relaxes the H00 printable-nonspace guard is SAT. This gives a concrete witness
that the HWEB00 guard is material. The model fixes GET, excludes targets longer
than three bytes, and models language conditions rather than either parser's
scanner implementation. It does not prove scanner/source equivalence. HWEB08
requires canonical CRLF; HWEB00 independently accepts LF or CRLF.

Run from the repository root with the pinned tools:

```sh
HWEB_GO=/path/to/pinned/go/bin/go \
  /path/to/pinned/python/bin/python3.13 \
  code/packages/python/historical-web/verification/sat_http10_request_line.py
```

## HWEB23 HTTP/1.0 status-line SAT and finite probe

`sat_http10_status_line.py` bit-blasts the exact `HTTP/1.0 SP 3DIGIT SP
reason CRLF` skeleton for reason lengths zero through three. It constrains the
status to ASCII digits with a first digit from 1 through 5 (the profile's
100–599 range), and reason octets to HT or `0x20..0xff` except DEL. The model
checks valid empty and extension phrases, rejects NUL/LF/CR/DEL and code 600,
and requires SAT witnesses after weakening the digit, class-range, or
reason-octet guard. These are byte-language queries, not an unbounded proof of
the Python source.

The same script checks that the current module bytes match committed `HEAD`,
then calls the public parser, encoder, and value constructor over all 1,000
three-digit code spellings and all 256 one-byte reason values. Six composed
phrase witnesses check preservation of empty, whitespace, HT, and high-byte
phrases and rejection of embedded CR/LF. The package's native assurance suite
separately owns the exhaustive 65,793 reason sequences of lengths zero through
two.

Run from the repository root with Python 3 and Go on `PATH`; set `HWEB_GO` to
select a pinned Go executable:

```sh
GOTOOLCHAIN=local python3 \
  code/packages/python/historical-web/verification/sat_http10_status_line.py
```

The run passed the bounded SAT queries and public finite replay: 1,000 code
spellings, 256 reason octets, and six composed witnesses. The replay is finite
source-linked conformance evidence; it does not establish behavior for every
possible multi-byte reason phrase or prove equivalence to RFC 1945 in general.
