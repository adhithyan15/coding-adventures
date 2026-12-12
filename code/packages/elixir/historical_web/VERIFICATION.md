# Historical Web Elixir assurance

This receipt records the public API assurance in
`test/historical_web_assurance_test.exs`, the optional Python differential
adapter, the Mix coverage gate, and the Windows BUILD projection audit. The
runtime source is from `f54197e583` and the tests call only
`CodingAdventures.HistoricalWeb`'s public functions and flat-arena accessors.

## Shared fixtures and finite HTTP domains

The suite reads `code/specs/fixtures/historical-web-v1/vectors.json` through
`CodingAdventures.TestBootstrap.CorpusJson.StrictJson`. It checks all 3 valid
requests, 6 invalid addresses, 8 invalid requests, 3 response bodies, 2 invalid
responses, all 13 HTML trees, and the single request/response/HTML exchange.
Tree projection checks exact tag, text, child order, and attributes; valueless
anchor attributes remain present as null in the arena but are omitted from the
fixture's semantic tree.

The independent request oracle sweeps all complete frames with payload lengths
0, 1, and 2 under LF and CRLF endings: `(1 + 256 + 256^2) * 2 = 131,586`
frames. It decides framing from the complete wire suffix, peeling CRLF before
LF. Exactly 17,954 frames are accepted; the count includes a payload-final CR
that is consumed as the LF frame's CRLF delimiter. Accepted addresses are
compared byte-for-byte. Every isolated response byte is also checked: 0x00
through 0x7F is preserved, and 0x80 through 0xFF raises `invalid_response` at
offset zero.

Typed error checks cover the public error kinds and exact request, address,
response, and malformed UTF-8 byte positions, including non-binary arguments.

## Arena and Unicode

The arena checks every zero-based node and attribute lookup, root count, parent
links, child/sibling traversal, and the single-owner attribute ranges. Returned
maps are detached; parsed text and attribute values have compact binary
storage, and parsing leaves the caller process dictionary unchanged. A
12,000-level ADDRESS input is traversed iteratively from the public arena.

The Unicode sweep covers each scalar from U+0000 through U+10FFFF except the
surrogate range (1,112,064 scalars), both as an isolated text document and as
one complete PLAINTEXT stream. Malformed continuations, overlong encodings,
truncated sequences, surrogate encodings, out-of-range values, and bad
interior bytes report their exact lead-byte offset. All 65,792 one- and
two-byte inputs are checked by a direct call to the same pinned OTP UTF-8
decoder used by the runtime, checking the public error translation and byte
offset.

## VER05, VER06, and Python parity

The real Elixir test bootstrap runs 900 deterministic VER05 generated
arbitrary-byte address cases against the independent printable-ASCII oracle.
The real VER06 engine runs 2,500 deterministic mutation iterations from six
HTTP and HTML seeds. Each mutation checks the request oracle, invokes the HTML
parser, and reports named coverage edges; the final report contains no crashes.

The optional `tests/parity_python.py` compares the Python reference with the
Elixir public parser on all 14 shared HTML/exchange documents and 5,000
fixed-seed generated grammar documents. The reproduced run used seed
`340280642`, Python 3.12.14, and corpus SHA-256
`be5515dfa75d7461e7a28c4f0cd4f7a23931b7b025d3490f9ebac8f3d63eb67a`;
all 5,014 trees matched. The adapter starts the pinned `elixir` executable and
loads the runtime module directly, so it does not depend on Mix's selected
build environment or the test-only bootstrap application. Both an unset
`MIX_BUILD_PATH` and an alternate
`MIX_BUILD_PATH=/tmp/historical-web-parity-alt-build` run produced the same
parity result. The adapter is optional because the Python reference package is
not a Mix dependency.

## Coverage and build fronts

With Elixir 1.18.4 and OTP 27.3.4.11, `sh BUILD` passed 9 ExUnit tests. Mix
reported 96.90% for `CodingAdventures.HistoricalWeb` and 96.91% overall; the
package enforces a 95% threshold. A disposable failing assertion made Mix exit
2. A temporary threshold increase from 95% to 97% made `mix test --cover`
exit 3 at 96.91%. Both temporary controls were removed/restored. The current
code is above the 95% production gate and below the 97% negative-control gate.

`BUILD_windows` uses the exact marker
`REM # build-tool: deps=elixir/test_bootstrap` and plain `cmd` commands. A
temporary Go build-tool projection check discovered the package from the exact
absolute repository root, overlaid `BUILD_windows`, and confirmed the Windows
graph edge `elixir/test_bootstrap -> elixir/historical_web`. The test was
removed after it passed. The repository Elixir Windows front audit passed all
12 tests after updating its pinned totals for this added root: 296 total roots,
295 native fronts, 286 package roots, 137 Windows overrides, and 159 canonical
fallbacks. The validator also passed when invoked with the exact absolute
repository root. No native Windows execution was available.

## Reproduction

From `code/packages/elixir/historical_web` with Elixir 1.18.4 and OTP 27.3.4.11:

```sh
sh BUILD
python3 tests/parity_python.py
```
