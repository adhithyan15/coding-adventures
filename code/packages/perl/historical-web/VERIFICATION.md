# Historical Web Perl assurance

This receipt covers the independent public-API suite in `t/00-assurance.t` and
the executable-line gate in `t/99-coverage.t`. The production implementation
under test is `CodingAdventures::HistoricalWeb` from HWEB14 runtime commit
`6c6a7760a2ceebf2bc4261ed52d107e398655ab3`; tests do not call private parser
helpers.

## Shared corpus and finite HTTP checks

The suite reads `historical-web-v1/vectors.json` as raw bytes through the Perl
test bootstrap's strict JSON reader. Invalid JSON or missing/empty required
categories aborts the test. It replays all 3 valid request vectors, 6 invalid
addresses, 8 invalid requests, 3 response bodies, 2 invalid responses, all 13
HTML trees, and the 1 end-to-end exchange. The LF request vector must parse as
given, while the encoder is checked independently for canonical CRLF output.

The short-wire enumeration checks every payload of length 0, 1, and 2 under
both LF and CRLF endings: `(1 + 256 + 256^2) * 2 = 131,586` complete wire
frames. Its oracle first peels CRLF when the whole wire ends in CRLF, otherwise
LF. Thus a payload-final CR before an LF terminator is framing CR, while a
payload-final CR before explicit CRLF remains address data and is rejected.
Exactly 17,954 frames are accepted, and accepted values are compared byte for
byte. The response decoder is independently swept across all 256 isolated
octets: ASCII 0x00–0x7F is preserved and 0x80–0xFF raises the typed
`invalid_response` error.

## HTML, ownership, and Unicode

Tests verify exact arena trees from every shared fixture and the exchange,
including empty paragraph markers, sibling text, SGML list/definition scope,
raw modes, comments, malformed tags, unknown tags, and entity decoding. Extra
cases cover duplicate/valueless/empty anchor attributes, quoted and unquoted
Unicode values, malformed anchor attributes, Unicode next to malformed
markup, raw-end candidates in XMP and LISTING, and PLAINTEXT through EOF.
Arena invariants are checked on fuzz outputs, and a 12,000-deep ADDRESS input
checks iterative construction, sibling links, and repeated unmatched end-tag
lookup without recursive traversal.

The Unicode check packs every valid scalar from U+0000 through U+10FFFF except
the 2,048 surrogate code points, asserts the exact 1,112,064-scalar count, and
round-trips the full source as one text node. Each isolated surrogate is also
rejected at character offset zero; U+10FFFF is preserved and U+110000 is
rejected. Unflagged 0xFF HTML input is treated as U+00FF. HTTP tests distinguish
flagged Latin-1 downgrading, non-downgradable characters, malformed flagged
byte storage, and immutability of the caller's scalar.

## VER05, VER06, parity, and coverage

The real Perl bootstrap engines run 900 deterministic VER05 cases across an
arbitrary-byte full-wire oracle and generated valid printable-address
round-trips. VER06 runs 2,500 deterministic mutations from valid and malformed
HTTP/HTML seeds. Its target compares the HTTP parser with the independent
oracle on every input, requires valid unflagged HTML input to parse, verifies
arena links/ownership ranges, and reports named edges for HTTP acceptance,
rejection, HTML elements, text, and attributes.

The optional `t/parity_python.py` audit compares the Python reference parser
against a separate Perl public-API adapter. It checks all 14 source documents
from the shared HTML/exchange fixtures plus 5,000 fixed-seed generated
grammar-bearing documents. The recorded run used Perl 5.40.1 and Python 3.13.17, seed
340280642, and corpus SHA-256
`8852f7581098168b8a21b9bb68e48c2e17becc9bd46d84dc2f5c00aa1505a452`.
It is intentionally optional and is not required by either package build
front because the Python source package is not a Perl test dependency.

On Perl 5.40.1, the package build passed 410 tests. The debugger-hook recorder
reported 94.64% executable-line coverage (353/373) and enforces a 94% minimum.
This is a lower bound, not branch coverage: Perl attributes many multiline
branch bodies, hash-constructor continuations, and conditional assignments to
their enclosing line, so the debugger cannot report them independently. The
remaining source lines in that lower-bound report were 104, 224, 237, 380,
391, 400, 408, 430, 437, 464, 488, 501, 502, 504, 506, 512, 526, 616, 617,
and 620. These are multiline branch bodies, constructor continuations,
conditional assignments, or ternary expressions attributed by Perl to another
line. The corresponding request framing, tag parsing, tree append/link,
scoped close, text flush, and raw-mode behaviors are exercised by the public
fixtures and targeted cases above. No separate branch percentage is claimed.

The bounded Unicode admission proof is owned by the shared verification model
in [`verification/README.md`](verification/README.md), backed by
`verification/sat_unicode_scalar.py`. It compares the parser's codepoint
predicate with the independently expressed valid-scalar partition over 32-bit
and 64-bit unsigned ordinal domains. Mismatch is UNSAT at each width; legal
scalar and the two weakened-guard witnesses are SAT. The model assumes
`utf8::valid` and exact nonnegative `ord` values; it does not prove Perl SV/IV
representation, invalid storage handling, parser scanning, or the complete
HTML grammar. This suite exercises those runtime paths independently and does
not copy the solver or claim an unbounded scanner proof.

## Reproduction

From `code/packages/perl/historical-web` with Perl 5.40.1:

```sh
sh BUILD
PERL=perl python3 t/parity_python.py
```

Two disposable negative controls were also run: inserting an intentional
`Test::More::fail` made the test process exit 1, and running the coverage test
with `HWEB_LINECOV_MIN=100` failed its coverage assertion. The threshold knob
cannot lower the 94% normal gate or exceed 100%. Neither control file is
retained in the package.

`BUILD_windows` uses the repository's native Strawberry Perl runner and declares
the test-only `perl/test-bootstrap` dependency. Windows execution was not
available for this verification run.
