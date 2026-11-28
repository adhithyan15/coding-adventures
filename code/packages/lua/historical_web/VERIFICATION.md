# Historical Web Lua verification

This receipt covers the public API tests in `tests/test_historical_web.lua`,
the optional Python parity adapter in `tests/parity_python.py`, LuaCov's
executable-line gate, and the Windows-projected build graph check.

## Shared fixtures and finite HTTP domains

The Lua test reads `code/specs/fixtures/historical-web-v1/vectors.json` with
`lua/test_bootstrap`'s strict JSON reader. It replays all 3 valid HTTP/0.9
requests, 6 invalid addresses, 8 invalid requests, 3 response bodies, 2
invalid responses, all 13 HTML tree fixtures, and the 1 end-to-end exchange.
HTML fixture trees are compared exactly through the zero-based arena API.

An independent request oracle peels CRLF only when the entire wire ends in
CRLF, otherwise it peels LF, then checks `GET ` and the printable-ASCII
address domain. Every payload of length 0, 1, and 2 is replayed under both
endings: `(1 + 256 + 256^2) * 2 = 131,586` complete frames. The implementation
agrees on all cases; 17,954 are accepted. The response decoder is swept over
all 256 isolated octets: ASCII 0x00–0x7F is preserved, and 0x80–0xFF is
rejected with `invalid_response`.

## HTML arena, Unicode, and generated tests

The arena test checks the zero-based node and attribute accessors, all child and
root sibling links, parent references, and attribute ownership ranges. A
12,000-deep ADDRESS document checks iterative parsing and traversal. Mutating
returned node and attribute snapshots does not alter the private arena.

The Unicode test checks scalar boundaries, then round-trips every scalar from
U+0000 through U+10FFFF except the surrogate range as one text node: 1,112,064
scalars in total. Malformed one-, two-, three-, and four-byte sequences cover
standalone continuations, overlong forms, truncated sequences, surrogates,
above-maximum code points, and invalid interior bytes; each reports the exact
zero-based lead-byte offset. The test also compares parser acceptance and exact
failure offsets with Lua's built-in `utf8.len` for all 65,792 one- and two-byte
strings; accepted text is checked after the profile's CRLF-to-LF normalization.

The real Lua test bootstrap runs 900 deterministic VER05 generated arbitrary
byte-address cases against the independent wire oracle. VER06 uses the actual
fuzz engine for 2,500 deterministic mutation iterations from six HTTP and HTML
seeds, checks oracle agreement and arena ranges, and records no crashes. The
engine executes those six initial corpus entries plus the 2,500 mutations.

The optional `tests/parity_python.py` compares Lua and the Python reference on
all 14 shared HTML/exchange source documents and 5,000 fixed-seed grammar
documents. The run used seed `340280642`; Lua and Python trees matched on
5,014/5,014 documents.

## Coverage and build validation

With Lua 5.4.7, Busted 2.3.0, and LuaCov 0.17.0, `sh BUILD` passed: 11 normal
tests and 7 coverage-mode tests. LuaCov measured 320/325 executable lines
(98.46%) in `src/coding_adventures/historical_web/init.lua`; `check_coverage.lua`
enforces at least 95%. Coverage mode omits the exhaustive loops and VER fuzz
campaign because the fuzz engine owns Lua's debug hook; those checks run in the
normal, non-coverage suite.

Two coverage controls behaved as intended: `HWEB_LINECOV_MIN=94` is rejected
because the gate floor is 95%, and `HWEB_LINECOV_MIN=100` fails against the
measured 98.46%. A disposable Busted assertion failure exited nonzero and was
removed afterward.

For Windows projection, Go build-tool discovery was run with the Windows
`BUILD_windows` overlay. It selected `lua/historical_web`, read the `REM #
build-tool: deps=lua/test_bootstrap` declaration, resolved the edge
`lua/test_bootstrap -> lua/historical_web`, and passed BUILD validation for the
package and its dependency. The Windows-specific Lua `-e` runner and LuaCov
report invocations were also run on Linux with equivalent LuaRocks Lua/module
paths; the normal run passed, and a disposable failing Busted case exited 1.
No native Windows machine was used for this receipt.

From `code/packages/lua/historical_web`, the primary reproduction is:

```sh
sh BUILD
```

The optional Python parity reproduction is:

```sh
LUA=lua python3 tests/parity_python.py
```
