# Bounded SAT evidence

## HWEB31 HTTP/1.0 response head

This receipt is for exact release-tested head
`604f7dd987f1df98e290f0d5f2d14a00df609d56`, based on verified H30 squash
`00b125b091edb1ecffef058911e67a7ab6998236`. The HWEB31 parser source SHA-256
is `fd016d27aa059b4432e1ed26539dabd7e5e63b0e61cb0150f6012421f2008688`.

The rebased native assurance at `21c6b98caa` passed 150 tests with 99.17%
package coverage. HWEB31 has 27/27 source statements and 10/10 branch outcomes
covered. Ruff and capability analysis passed. The fixture contains 10 positive,
25 negative, and 6 type-error rows. An installed-wheel response-head probe
passed.

The native suite checks 512 raw and 512 constructive properties. A 5,000-case
status/block matrix combines statuses 100–599 with two valid blocks, producing
1,000 accepted heads. Additional finite checks cover 512 status-line
terminator substitutions, 512 block terminator substitutions, and all 256
possible suffix bytes. Stress checks include 20,000 headers and a 100,000-byte
reason phrase. Each guided `sys.monitoring` fuzz campaign ran 2,048 iterations
with no crashes, timeouts, or OOMs. The status/block raw-wire campaign reached
218 edges and the structured campaign reached 189 edges.

An independent anchored-grammar comparison checked 144,778 bounded response
heads, of which 105,899 were accepted. Acceptance and exact composed results
matched in pinned CPython 3.13.17 normal and optimized modes.

The H28–H31 source-pinned proofs and public API replays passed in normal and
optimized modes. Run HWEB31 proof from this package directory with pinned Go
and CPython 3.13.17:

```sh
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 verification/sat_http10_response_head.py
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 -O verification/sat_http10_response_head.py
```

HWEB31's structural proof covers 12 fixed traces and 13 symbolic queries,
with weakened controls that produce SAT witnesses. Its compiled public API
replay checks 13 cases, including exact result types, first-CRLF slicing,
status/header order and duplicates, raw bytes, malformed boundaries, suffix
rejection, and exact input types. These bounded checks do not model entity
bodies or prove the parsers without bound.

The rebased fixture-route change is `c9ac27c973`. It registers the exact HWEB31
vector path as a Python historical-web source input and preserves the prior
consumers and fallback inputs. A pinned uncached Go BUILD passed all 16
packages, `go vet` passed, and the Windows amd64 driver and test cross-compiled
on Linux. A true detached fixture-only check used temporary commit
`18c2d5eda7`, which changed only the HWEB31 vector path. The top-level route
and Darwin, Linux, and Windows overrides each selected only
`python/historical-web`; the release branch was restored clean afterward.

Reproduce the Python package suite from this package directory with pinned
CPython 3.13.17:

```sh
UV_PYTHON=/path/to/cpython-3.13.17/bin/python3.13 UV_OFFLINE=1 bash -e BUILD
```

HWEB31 composes one HWEB23 status line and one complete HWEB30 header block,
including the required empty CRLF line at EOF. The immutable result preserves
the validated status and ordered raw field records. It does not include an
entity body, interpret status codes or headers, combine duplicates, or
calculate message framing. The contract is in
[`HWEB31-http10-response-head.md`](../../../../specs/HWEB31-http10-response-head.md)
and follows RFC 1945 §§4.1, 6, and 6.1.

## HWEB30 HTTP/1.0 header block

On release head `d8d81da488f539dc3d15e293099b045331da095c`, pinned CPython
3.13.17 `UV_OFFLINE=1 bash -e BUILD` passed all 141 tests with 99.14% package
coverage. The HWEB30 parser module from rebased native commit `e402b5ff8f` has
SHA-256
`2b9fa8b7c09bf59074db2d6d4e20663be3037e4698b2dc8586ff11b4fbd9fe0b`.
The parser has 19/19 statements and 8/8 branch outcomes covered. Capability
analysis and Ruff passed. The shared fixture contains 12 valid and 24 invalid
rows, plus 6 type-error rows. Accepted fixture fields match the HWEB29 parser
line by line.

The assurance suite checks 37,449 short physical-row histories, all 256 value
octets, 512 final-terminator substitutions, and 256 suffix bytes after the
block terminator. It also checks 512 raw-block and 512 constructed-record
properties, plus a 20,000-field ordered stress block. Each of two bounded VER06
campaigns ran 2,048 iterations under `sys.monitoring`. The raw-block campaign
reached 108 edges and the row-history campaign reached 97 edges. Both had no
crashes, timeouts, or OOMs.

Reproduce the package suite from this package directory with pinned CPython
3.13.17:

```sh
UV_PYTHON=/path/to/cpython-3.13.17/bin/python3.13 UV_OFFLINE=1 bash -e BUILD
```

An independent anchored-regex comparison checked 185,348 bounded and composed
wires, with 4,259 accepted. Every result matched the public API in pinned
CPython 3.13.17 normal and optimized modes. A separate stress case parsed
20,000 fields.

The source-pinned SAT and API runner passed in normal and optimized modes.
Run from this package directory with pinned Go and Python executables:

```sh
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 verification/sat_http10_header_block.py
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 -O verification/sat_http10_header_block.py
```

The HWEB28, HWEB29, and HWEB30 source-pinned proof runners passed in normal and
optimized modes on this release head. The HWEB30 runner pins HWEB30, HWEB29,
and HWEB23 semantic helper sources and checks
the public parser aliases. Its Go CDCL model checks 11 fixed and 10 symbolic
queries over up to four abstract `FIELD`, `BLANK`, or `BAD` atoms followed by
EOF, including weakened SAT witnesses. The model abstracts each HWEB29 line as
one atom. It does not model field bytes, start lines, entity bodies, or message
framing. The exact-source public API replay checks 13 cases covering empty,
ordered and duplicate fields, opaque values, invalid boundaries, and input
types. These are finite, bounded checks rather than whole-parser proof.

On the exact release head, the exact uncached pinned Go BUILD passed all 16
packages and `go vet` passed. The Windows amd64 driver cross-compiled on Linux.
For fixture routing, a temporary detached one-commit change modified
only the HWEB30 vectors. The top-level route and Darwin, Linux, and Windows
overrides each selected exactly `python/historical-web`. The Go route change
is at rebased commit `fbd2c71ac2`. An isolated HWEB30 wheel install also
parsed an ordered block with duplicate fields.

HWEB30 parses zero or more complete HWEB29 field lines followed by one empty
CRLF line. The profile covers ordered duplicate fields, original names and
opaque values, the empty block, exact final-line handling, malformed-line
refusal, and atomic errors. Start-line and entity-body parsing, field
combination, and message framing belong to later profiles. The contract is in
[`HWEB30-http10-header-block.md`](../../../../specs/HWEB30-http10-header-block.md)
and its grammar follows RFC 1945 §§4.1–4.2.

## HWEB29 HTTP/1.0 header field line

The native receipt is for parser SHA-256
`248db03e16e5e7f8706041b8fb53c222bfc81882318b1bf698446f3210aa3909`.
Pinned offline CPython 3.13.17 `bash -e BUILD` passed 132 tests with 99.11%
package coverage. The parser has 35/35 statements and 14/14 branch outcomes
covered. Capability analysis and Ruff passed. Fixture coverage includes 15
positive, 33 negative, and 6 type-error rows.

The assurance suite checks all 256 possible single octets in both field-name
and field-value positions, all 65,536 two-octet combinations in each position,
and exact parity between the value-octet rule and HWEB23's RFC TEXT predicate
over all 256 octets. It also runs 512 raw-wire and 512 constructed-field
properties. Each of two bounded VER06 campaigns ran 2,048 iterations under
`sys.monitoring`. The raw-wire campaign reached 63 edges and the constructed
field campaign reached 71 edges. Both had no crashes, timeouts, or OOMs.

Reproduce the package suite from this package directory with pinned CPython
3.13.17:

```sh
UV_PYTHON=/path/to/cpython-3.13.17/bin/python3.13 UV_OFFLINE=1 bash -e BUILD
```

An independent anchored-regex oracle compared acceptance and exact parsed
fields for 143,874 complete wires. The parser accepted 60,842, with results
matching the oracle in pinned CPython normal and optimized modes. An isolated
wheel import also confirmed that raw field values are preserved.

The source-pinned SAT and public API runner passed in normal and optimized
CPython 3.13.17 modes. Run from this package directory with the pinned Go and
Python executables:

```sh
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 verification/sat_http10_header_field_line.py
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 -O verification/sat_http10_header_field_line.py
```

The runner pins the HWEB29 parser and HWEB23 semantic helper source hashes,
then checks that the package's public parser and value-object aliases refer to
the pinned module objects. Its source-observed byte-class miters compare
acceptance of all 256 possible field-name and field-value octets with the
independent RFC rules. Fifteen fixed candidate-wire controls and seven
symbolic Go CDCL queries check bounded layouts with 1–4 name bytes and 0–4
value bytes. The models check the required colon and terminal CRLF, reject
interior folded CRLF, and use weakened controls for those guards. The replay
performs 1,045 exact public and direct-construction checks, including the full
single-octet name/value domains and HWEB23 TEXT parity. This is finite,
line-scoped evidence, not a proof of HTTP message parsing or framing.

The fixture-only Go build-tool route commit
`440082e0397038984d45efd1cc3810860d3feab7` selected exactly the Python
historical-web package on Darwin, Linux, and Windows.

The profile parses one complete `field-name:value CRLF` line into immutable
byte fields. It preserves original name spelling and all permitted value
bytes, including whitespace, high bytes, and colons. It does not trim the
value or implement folding, repeated-field combination, header-block parsing,
or message framing. See the exact grammar and RFC 1945 §§2.2/4.2 context in
[`HWEB29-http10-header-field-line.md`](../../../../specs/HWEB29-http10-header-field-line.md).
The adjacent-colon form is valid under the ABNF even though the RFC prose
describes a customary space after the colon.

## HWEB28 HTML 2.0 document shell

The native receipt is for commit `ad881a6e`. The HWEB28 parser module has
SHA-256
`79959b4ce0b06ea6a10e48eb737dce5d1b460e8c9fdf2bbf844f01580753849b`.
Pinned offline CPython 3.13.17 `bash -e BUILD` passed 121 tests with 99.06%
package coverage. The parser has 87/87 statements and 58/58 branches covered,
and the capability and Ruff checks passed. The suite covers 20 positive, 35
negative, and 4 wrong-type fixture rows, all 64 presence/omission forms for
the six optional shell start and end tags, and 271,453 finite token histories.
It also checks 768 constructive text properties, hostile input types, and
100,000-character title and body strings.

Each of two bounded VER06 campaigns ran 2,048 iterations. The token campaign
reached 374 edges and the raw-source campaign reached 357 edges under
`sys.monitoring`. Both had zero crashes, timeouts, or OOMs. An isolated offline
wheel install also passed an import and inferred-shell probe.

Reproduce the package suite from this package directory with the pinned
CPython 3.13.17 installation:

```sh
UV_PYTHON=/path/to/cpython-3.13.17/bin/python3.13 UV_OFFLINE=1 bash -e BUILD
```

An independent scratch reference compared 177,156 short inputs, of which 392
were accepted, and 8,192 constructed inputs covering all 64 shell-tag
presence/omission forms. Every accepted result matched in pinned CPython
3.13.17 normal and optimized modes. This temporary comparison harness was not
committed.

The source-pinned SAT and public API runner passed in normal and optimized
CPython 3.13.17 modes. From this package directory, run with pinned Go and
Python executables:

```sh
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 verification/sat_html2_document_shell.py
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 -O verification/sat_html2_document_shell.py
```

The runner pins the parser module and HWEB00 decoder/tree module by hash. It
checks that the package's public parser name is the exact function object from
the pinned parser module, so unrelated additions to `__init__.py` do not
invalidate the receipt. It checks 19 fixed and 5 symbolic bounded Go CDCL
queries plus all 64 optional-shell-tag combinations. Its public API
replay checks 80 exact cases: eight ordinary semantics, 64 tag combinations,
seven refusals, and one wrong-type input. This is bounded structural and finite
source-linked conformance evidence, not a general SGML proof.

The fixture-only Go build-tool projection at `faf94d2f` selected exactly the
Python historical-web package for the HWEB28 fixture update.

The profile requires one explicit, closed TITLE and returns the fixed
`html/head/title` plus `html/body` shape. HTML, HEAD, and BODY starts may be
omitted and inferred according to the profile contract. Its verification
scope is limited to the shell tags and text behavior specified in
[`HWEB28-html2-document-shell-1995.md`](../../../../specs/HWEB28-html2-document-shell-1995.md).
This subset draws on RFC 1866 §§5.1–5.3 and §9.1 without claiming full SGML or
HTML conformance. HWEB00 demonstrates a different recovery tree, while XML01
requires explicit, case-matched tags.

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

## HWEB26 list slice

HWEB26 adds one-root, text-only `UL` and `OL` parsing. The tested parser
module has SHA-256
`418c7694e427fbd78a0681ef7e0ec7ff81d5ea2fdf2c527c5d873befe43738e9`.

The package's pinned offline build passed 113 tests with 98.86% total package
coverage. The HWEB26 parser itself reached 69/69 statements and 44/44 branch
outcomes. The capability check passed. HWEB26 coverage included 14 positive
and 24 negative fixture rows, 66,430 event-token words of lengths zero
through five, 768 arbitrary and 768 constructive properties, and two
2,048-iteration coverage-guided `sys.monitoring` fuzz campaigns, one for token
traces and one for raw sources. The token campaign reached 291 edges and the
raw-source campaign reached 305 edges. Neither had crashes, timeouts, or OOMs.
Additional checks cover 20,000 flat LI
items, omitted and required closing tags, and non-string proxy rejection. The
Go build-tool fixture-only projection at
`ad6cb209` selected `python/historical-web` only for this fixture change.
Reproduce from this package directory with the project's pinned CPython
3.13.17 installation:

```sh
UV_PYTHON=/path/to/cpython-3.13.17/bin/python3.13 UV_OFFLINE=1 bash -e BUILD
```

An independent temporary regex-grammar harness also matched the public API in
normal and optimized CPython 3.13.17 modes. Its explicit mismatch checks do not
depend on Python `assert`. It compared 111,111 bounded event sequences (104
accepted), plus three longer sources: 85,009 characters before normalization
for 5,000 flat list items, 60,013 characters rejected at unsupported markup
inside an item, and 150,013 characters exercising long text with Unicode,
entity decoding, CRLF normalization, and text preservation. This temporary
scratch harness was not committed. The `BUILD` command above is the
reproducible package-suite command.

The verification scope defined by HWEB26 includes required matching list
closures and at least one item, explicit and implied `LI` end handling, empty
items, one-root and text-only restrictions, separator whitespace ownership,
CRLF normalization, one-pass entity decoding, case folding, atomic rejection
of malformed or unsupported markup, and `TypeError` for non-string input.
Cross-profile examples should preserve the supported UL tree in HWEB00 while
showing that HWEB06 rejects list markup, and distinguish HWEB26's ordered OL
tree from HWEB00's behavior of skipping unknown OL tags. XML01 accepts an
equivalent explicitly closed, case-matched form while rejecting omitted or
mismatched end tags. The XML01 comparison was run against its parser API.

The pinned HWEB26 SAT check passed in both normal and optimized CPython 3.13.17
modes. It checks 14 fixed transition traces and 8 symbolic queries using at
most seven event slots, plus 12 public API probes tied to the parser hash
above. The bounded model covers list kind, required nonempty root, LI closure,
matching required list end, one-root scope, and mutation controls. It abstracts
text and whitespace tokens, and does not model the scanner, entity values,
tree construction, or unbounded sources. From this package directory, run
both modes with pinned Go and Python paths:

```sh
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 verification/sat_html2_lists_1995.py
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 -O verification/sat_html2_lists_1995.py
```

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

## HWEB38 HTTP/1.0 Content-Length value

The native receipt is for commit `58c6a6af`. The parser source SHA-256 is
`119bb540350f1a069acae83f1aca8f8a11789a45a06f11bdc95e350ccc9358fa`. Pinned
offline CPython 3.13.17 `BUILD` passed 159 tests with 99.20% package coverage.
HWEB38 had 26/26 statement and 14/14 branch coverage, with zero capabilities
and Ruff findings.

The suite replays 10 positive, 17 negative, and six type-error fixture rows.
Finite checks cover all 256 octets, 4,864 digit-position cases plus 512 edge
cases, and 100 plus 1,800 boundary substitutions. Stress includes a 100,000-
digit value. Two generated properties each ran 512 cases, and the two
coverage-guided fuzz targets each ran 4,096 iterations without findings.
Independent normal and optimized runs compared 157,191 inputs, with 12,594
accepted, including a 250,000-digit case.

The source-pinned SAT and finite API runner passed in normal and optimized
CPython 3.13.17 modes. Run from the package directory with pinned Go and Python
executables:

```sh
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 verification/sat_http10_content_length_value.py
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 -O verification/sat_http10_content_length_value.py
```

The runner pins parser source SHA-256
`119bb540350f1a069acae83f1aca8f8a11789a45a06f11bdc95e350ccc9358fa`. It
passed 790 source API checks, nine byte-class SAT controls, and five finite
boundary controls. Its equivalence model enumerates 30 pairs formed from the
three accumulator values `q−1`, `q`, and `q+1` and digits 0–9. The table-coded
guard and multiply-add results have an equality witness (SAT), while a required
mismatch is UNSAT. These are finite checks of the selected table rows around
the signed 64-bit teaching limit. The source-pinned API probe also replays a
10,000-zero prefix and a 10,000-digit overflow. The earlier independent
comparison above includes a 250,000-digit case.

The full Go overlay and vet passed. The exact fixture-only full-workspace
route changed only the HWEB38 vector path and selected only
`python/historical-web`. Linux, macOS, and Windows overrides selected the same
package. An isolated wheel imported the HWEB29 field parser, parsed the HWEB38
maximum, and rejected the maximum plus one.

See the [HWEB38 contract](../../../../specs/HWEB38-http10-content-length.md)
for its ASCII decimal grammar, SP/HT-only outer trimming, and signed 64-bit
teaching bound.

## HWEB40 HTTP/1.0 request head

The native receipt is for rebased commit `c07cd52d56`. The parser source
SHA-256 is `fcf4c405fb6f6ef63e384a18976e2f8410198e46677bb62378bee655367df7e6`.
Pinned offline CPython 3.13.17 `BUILD` passed 169 tests with 99.23% package
coverage. HWEB40 had 28/28 statement and 10/10 branch coverage.

Run the package suite with pinned CPython 3.13.17 and repository uv 0.13.7
in offline mode from this package directory:

```sh
UV_PYTHON=/path/to/cpython-3.13.17/bin/python3.13 UV_OFFLINE=1 bash -e BUILD
```

The shared vectors contain eight positive, 25 negative, and six type-error
cases. The suite also checks a 7,168-case finite composition matrix, two
512-case generated properties, and two 2,048-iteration coverage-guided fuzz
runs. Stress cases include a 100,000-byte target and 10,000 header fields.
Independent exact-wire comparison checked 58,284 inputs, with 630 accepted,
in normal and optimized CPython modes. Separate long-input checks exercised a
50,000-byte target and 20,000 fields.

The source-pinned proof passed in normal and optimized CPython modes. Run from
the package directory with the pinned Go and Python executables:

```sh
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 verification/sat_http10_request_head.py
HWEB_GO=/path/to/pinned/go/bin/go /path/to/cpython-3.13.17/bin/python3.13 -O verification/sat_http10_request_head.py
```

The runner pins HWEB40 source SHA-256
`fcf4c405fb6f6ef63e384a18976e2f8410198e46677bb62378bee655367df7e6` and its
component parsers. The exact public API and constructor replay passed 300
checks. The reused HWEB31 structure model passed 12 fixed traces and nine
symbolic queries. Its abstract STATUS atom represents an already-validated
HWEB08 request line. The structural queries check bounded composition with
already-validated atomic components. Source-linked public API probes separately
exercise exact byte inputs, constructors, and component boundaries.

An isolated wheel imported the installed module, preserved two repeated raw
header values containing HT and a high octet, and rejected the HWEB00 simple
request line and a suffix after the final blank line.

The full HWEB29 baseline and the HWEB40 overlay each passed all 16 Go
build-tool packages. Vet passed on the overlay. Fixture-only routing at
`7d123b69` changed only the canonical HWEB40 request-head vector and selected
exactly `python/historical-web` overall and in Linux, Darwin, and Windows
overrides. See
[HWEB40](../../../../specs/HWEB40-http10-request-head.md) and the
[canonical request-head vectors](../../../../specs/fixtures/historical-web-http10-request-head-v1/vectors.json)
for the exact composition boundary. The parser requires the first CRLF to end
the request line and the final blank-line CRLF to end the entire input.

## HWEB42 HTML 2.0 decimal references

The parser source SHA-256 is
`99387b56984242fc675d7daef9508bced3dd9404b884fa0c22d482bb4e5c3f6e`. An
independent exact-source comparison checked 26,579 wire strings in normal and
optimized Python modes, with 9,611 accepted. It also exercised a 250,000-digit
leading-zero/overflow case and 50,000 repeated references.

A paired behavior check against XML01 confirmed the grammar distinction:
HWEB42 decodes `&#60;`, accepts `&#65 suffix` without a semicolon, leaves
`&#x1F680;` literal, and rejects `&#128640;` as outside its document set.
XML01 decodes decimal and hexadecimal rocket references, and rejects the
missing-semicolon `&#65 suffix` form.

The corrected pinned package `BUILD` passed 179 tests with 99.28% overall
coverage. HWEB42 had 41/41 statement and 20/20 branch coverage. Ruff and
capability checks were clean.

The shared fixture SHA-256 is
`232fe8887218208b07242816e3de46d6c13a489a04884f5496cfce59a66d7f41`. It
replays 16 positive, 14 `ValueError`, six non-string type-error, and three
metadata/XML comparison rows. Native tests and the source-pinned replay call
each of the six type-error values and retain separate bytes and string-subclass
controls. Other finite checks include 512
position-and-delimiter cases, 128 ASCII follower cases, and a 100,000-digit
zero/overflow input. Two generated VER05 properties ran 512 cases each, and
two coverage-guided fuzz campaigns each ran 2,048 iterations.

The source-pinned proof passed in normal and optimized Python modes. Run from
the package directory with pinned Go and Python executables:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_html2_decimal_references_1995.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_html2_decimal_references_1995.py
```

The source-pinned proof SHA-256 is
`7d01d0b46b8c2e6a27d542c110253dcdc41755dec72629b4bf49299bc690294b`. It binds
the parser source SHA above and the fixture SHA above. Its public API replay
passed 53 focused checks, including every shared type-error value, a bytes
control, a string-subclass control, and the valid `&#65;` positive vector. The
bounded model
passed seven byte-class queries, five delimiter queries, seven assigned-
position queries, six numeric queries, and three one-pass output-stage
queries. The numeric miter checks every 8-bit accumulator value against every
4-bit decimal digit using exact bounded arithmetic across all 2,560 pairs. The
one-pass model is an abstract output-stage trace that checks emitted output is
not scanned again. These source-linked finite checks address the selected
character classes, numeric step, and no-rescan behavior.

An isolated installed wheel decoded optional-semicolon, one-pass, literal named
and hexadecimal, and CRLF examples. It rejected unused positions, overflow, and
ambiguous missing-semicolon forms. The check also confirmed HWEB06 continues
to preserve its existing literal numeric-reference text behavior.

After the HWEB42 rebase, the pinned HWEB42 package `BUILD` passed again. The
source-pinned HWEB42 proof passed in normal and optimized modes. The coordinator
also repeated the pinned package `BUILD` and source-pinned proof checks for
HWEB40 and HWEB28.

The HWEB42 fixture route was added at delivery-branch commit
`fbafa954be31a5b48f65ca6760e20bf722f1d833`. In a private fresh-main projection
rehearsal using the exact H42 tree, the pinned Go build-tool test suite passed
all 16 packages, `go vet ./...` passed, and the build-tool and test binary
cross-compiled for Windows amd64. Eleven one-fixture plans selected the
expected packages on top, Linux, Darwin, and Windows: HWEB06 paragraphs chose
Go, Python, and Rust; the eight earlier Go/Python profiles chose both; HWEB40
request-head and HWEB42 decimal references chose Python only. The HWEB42 plan
changed only its canonical vectors and selected `python/historical-web` on all
four targets. The rehearsal used the H42 tree over the then-projected H41
parent; the final H42 tree is identical.
The contract is
[HWEB42](../../../../specs/HWEB42-html2-decimal-references-1995.md) and the
canonical vectors are
[historical-web-html2-decimal-references-v1](../../../../specs/fixtures/historical-web-html2-decimal-references-v1/vectors.json).
