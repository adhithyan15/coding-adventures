# Historical Web (Go) verification

## HWEB32 HTML 2.0 document shell

The native receipt is for commit `3d57f4d0`. The parser source SHA-256 is
`2b6bcc17a73bb2650c152ae6e3d968bcd45d527eb3d0e405b1fa64ccab85af0c`.
Pinned Go `BUILD`, race tests, and `go vet` passed. Package coverage was 96.9%.
Every helper function had 100% coverage. The public parser had 97.6% coverage,
with only the failure branch for an invalid state after a transition-valid
inference path unvisited by valid public input. Windows amd64 cross-compilation
passed.

From this package directory, reproduce the Go checks with the pinned Go 1.26
toolchain on `PATH`:

```sh
bash -e BUILD
```

The suite replays all 20 positive and 35 negative canonical vectors and checks
all 64 shell-tag presence/omission variants. Other finite domains include
177,156 token words, 768 single-byte placements, 65,536 two-byte combinations,
and 512 valid plus 512 invalid generated properties. The HWEB32-specific Go
marker and raw-source fuzz targets each ran 2,500 iterations. Both existing
Go fuzz targets also ran their 2,500-iteration budgets. Stress checks include
one MiB of title and body text.

The reproducible Go/Python/byte-oracle parity runner is part of `BUILD`. Its
16,744 cases include 55 fixture rows, 64 shell variants, 16,105 token words,
8 crafted inputs, and 512 generated inputs. Go, Python HWEB28, and the
independent byte oracle agreed on complete trees and errors throughout that
corpus. An independent comparison also checked 185,348 valid-UTF-8 inputs
(8,584 accepted), seven original-byte error offsets, and all 256 byte values
in title and body text.

The source-probed finite SAT runner passed in normal and optimized Python
modes with the pinned Go toolchain and repository CDCL bridge:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_html2_go_document_shell.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_html2_go_document_shell.py
```

It matched all 90 reachable state/event rows and rejected 65,446
out-of-domain enum pairs. It checked 780 tag-scanner boundary probes, eight
fixed structural traces, two symbolic TITLE queries, and subtraction guards
at widths 6, 7, and 8 with legal, out-of-bounds, and weakened controls. This
is finite structural and arithmetic evidence. It does not prove the complete
parser or behavior outside the stated domains.

### Exact release validation

At release head `6d75c780012c3b1fb7f26da8511b481315ecc643`, the pinned Go
`BUILD`, race tests, and `go vet` passed. The full build-tool suite passed all
16 Go packages and vet. Windows amd64 package tests and the build-tool driver
were cross-compiled on Linux. HWEB32 and HWEB27 source checks passed in normal
and optimized Python modes.

Exact one-fixture discovery checks used HWEB32 shell commit
`c49c7350ac993c265facb647e4dcec20ddf70afc`, HWEB27 lists commit
`55d6ff6ac8872c597103f67f08c688d6d382caa0`, and HWEB31 response-head commit
`83842055475e02e7d2f1a7294ecf93d503ee76ed`. At the top level and on Darwin,
Linux, and Windows, shell and lists selected exactly `go/historical-web` plus
`python/historical-web`. Response head selected exactly `python/historical-web`.

HWEB32 returns the fixed `html/head/title` and `html/body` tree shape. TITLE
must be written and closed explicitly. HTML, HEAD, and BODY tags may be
inferred under the profile's omission rules. Verification scope includes
the allowed tag-presence combinations, title/body text, atomic failures, and
byte offsets against the original Go string. The Go parser preserves arbitrary
text bytes except for documented CRLF and one-pass entity transformations.
For valid UTF-8 sources its tree semantics match Python HWEB28. The contract
and canonical vectors are
[`HWEB32`](../../../../specs/HWEB32-html2-document-shell-go.md) and
[`historical-web-html2-document-shell-v1`](../../../../specs/fixtures/historical-web-html2-document-shell-v1/vectors.json).
This is a bounded text-only shell, not full SGML conformance.

## HWEB22 verification runners

These isolated checks exercise the HWEB06 Go parser without changing its
runtime, package tests, or dependencies. Run them from the Go package directory
after the parser source is committed at `HEAD`:

```sh
cd code/packages/go/historical-web
GOTOOLCHAIN=local python3 verification/parity_html2_go.py
GOTOOLCHAIN=local python3 verification/sat_html2_go_transitions.py
```

For a standard installation, scripts use `go` from `PATH`. Set `HWEB_GO` to
select a pinned Go binary explicitly.

`parity_html2_go.py` compares the public Go API against the Python reference
and a separate scanner/state oracle. Its corpus includes every shared HWEB06
vector, the HWEB00 comparison example, all 19,531 marker histories through
length six, and 2,048 seeded valid-UTF-8 markup inputs. It checks complete
trees, acceptance, error kind, and original UTF-8 byte offset.

`sat_html2_go_transitions.py` copies the exact committed Go parser sources into
a temporary same-package Go test, calls the private transition helper for all
15 mode/event pairs, and exhaustively rejects all 65,521 out-of-domain uint8
pairs. It compares the observed table with an independent HWEB06 table, then
builds bounded SAT queries from those observations with the repository Go
CDCL bridge. The state checks and bounded arithmetic controls at widths 2
(CRLF lookahead) and 3/4/5 (fixed tag spellings) apply only to the finite models
described in the output; the parity replay is separate evidence for the public
parser behavior.

The runners need Python 3 and Go. The temporary probe uses standard-library Go
packages, and SAT uses the
existing `code/packages/python/historical-web/verification/go_sat` bridge.

## HWEB27 HTML 2.0 list profile

The reviewed parser source is commit
`ec3cd3430c27b83cc3383ec502007b683816729e`, SHA-256
`48b9b4180b57fcb71b22734ea218aedf15af9fae2179f7ada08943d375f73eed`.
An independent, temporary scratch comparison (not a committed or reproducible
repository runner) compared 115,207 valid-UTF-8 inputs with HWEB26. It included
111,111 token histories and 4,096 constructed Unicode, markup, and entity
cases. Of those, 4,200 were accepted, and all accepted trees matched exactly.
The same scratch check confirmed seven original-byte diagnostic offsets and
preservation of all 256 possible byte values in item text, representing a
literal `<` via the recognized `&lt;` entity.

The reproducible source/SAT runner passed in standard and optimized Python
modes with the pinned Go toolchain and repository CDCL bridge. Run from this
package directory with Python 3 and Go available:

```sh
python3 verification/sat_html2_go_lists.py
python3 -O verification/sat_html2_go_lists.py
```

The runner verifies its source hash, probes all 63 reachable state/root/event
contexts and rejects 65,501 out-of-domain enum pairs. It checks truncated tags,
negative, past-end, and `MaxInt` offsets, then queries bounded structural
controls and fixed-width offset guards at widths 4 and 5, including a weakened
length-only control. The independent pinned Python 3.13.17 normal-mode run also
matched. These are finite transition and arithmetic models, not a proof of the
whole parser.

The pinned Go 1.26.1 `bash -e BUILD` run passed with 97.1% package statement
coverage and 100% statement coverage for every HWEB27 function. Its HWEB27
assurance cases covered 66,430 token words and all 65,793 byte payloads of
length zero through two inside list items. `go vet` and the race-enabled package
suite passed. The HWEB26 shared fixture hash was
`f8e73cf3529f8044d1cb88b86b9c6a0b20d3efdd3c316bdd6d50c98737bb26c5`.

Each build front end also ran 2,500 iterations with one worker for each of
`FuzzHTML2ListsTokenWords`, `FuzzHTML2ListsRawSource`, and
`FuzzHTML2ListsConstructedText`. All three campaigns passed and recorded 1, 3,
and 2 new interesting cases, respectively. Windows amd64 cross-compilation
passed. The fixture-only Go build-tool route selected exactly the Python and Go
historical-web packages in its Linux, Windows, and macOS projections.

The reproducible public API comparison passed against Python HWEB26. From this
package directory, run with the pinned Go and Python executables:

```sh
HWEB_GO=/path/to/pinned/go /path/to/pinned/python verification/parity_html2_lists_go.py
```

It compared 69,031 cases: 41 shared fixture and profile-comparison rows,
66,430 token words, 2,048 crafted markup/text inputs, and 512 constructed
valid lists. All 707 accepted inputs returned identical complete trees, and
all 68,324 rejected inputs were rejected by both parsers. The runner checks
acceptance and trees for this corpus; byte-offset diagnostics are checked by
the Go assurance tests and the scoped source-probe receipt above.

The independent Go assurance suite also checks 768 seeded mixed valid/invalid
histories against its transition oracle and 768 constructed valid lists,
including equivalence after removing optional `LI` end tags. Boundary tests
cover every byte value in item text, exact offsets, and atomic failures. Large
input checks parse 30,000 flat items and one MiB of item text, and ensure an
unclosed list returns no partial tree. These are bounded test domains, not
unbounded complexity or security guarantees.

The profile contract is in
[`HWEB27-html2-lists-go.md`](../../../../specs/HWEB27-html2-lists-go.md). It
requires a single `UL` or `OL` root, one or more text-only `LI` children, and a
matching explicit list end tag. Go diagnostics report zero-based byte offsets
in the original input, including after CRLF and multibyte UTF-8 source. For
valid UTF-8 inputs, the Go parser matches Python HWEB26 tree semantics on the
bounded parity corpus and shared vectors at
[`historical-web-html2-lists-v1/vectors.json`](../../../../specs/fixtures/historical-web-html2-lists-v1/vectors.json).

## HWEB33 HTTP/1.0 request line

The parser source is commit `3bbf97d29`, SHA-256
`6de56080d9ff01f23cae345ed41ba0780e42e53f16db51cd10a36a6d98943fae`.
An independent scratch comparison checked 214,787 wire cases against Python
HWEB08. It accepted 14,176 inputs and matched Go parsing and encoding on each
accepted wire. It also confirmed that parsed strings remain unchanged after
the caller mutates the original byte slice. This scratch checker was not
committed.

Pinned Go 1.26.1 `BUILD`, race tests, and `go vet` passed. Package coverage was
96.9%. Every parser and validation function had 100% coverage. Encoding had
91.7% coverage, with only the defensive `MaxInt` capacity-overflow guard
unexecuted. Fixture coverage includes 4 accepted and 17 invalid wires, 8
invalid methods, and 12 invalid targets.

Reproduce from this package directory with pinned Go 1.26.1 on `PATH`:

```sh
bash -e BUILD
```

Finite native checks covered 65,536 target-byte pairs, of which 4,356 were
valid, and 68,352 method-byte cases. The suite checked 2,048 version-byte and
1,024 framing-byte mutations, two 512-case generated properties, copy
ownership, and atomic errors. The package parity runner compared 69,150 cases
against HWEB08 and an independent byte oracle. The two HWEB33 coverage-guided
fuzz targets each ran 2,500 iterations. Four existing fuzz targets also ran
their 2,500-iteration budgets. Windows amd64 cross-compilation passed. This
was a cross-compile check, not a native Windows run.

The full Go overlay and `go vet` passed on the complete HWEB29 checkout. The
fixture-only route at `56754530c7` selected both Python and Go historical-web
packages on Linux, macOS, and Windows.

The source-coupled proof and exact-helper runner passed in normal and optimized
Python modes with the pinned Go CDCL bridge. Run from this package directory:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_http10_go_request_line.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_http10_go_request_line.py
```

The runner verifies source SHA-256
`6de56080d9ff01f23cae345ed41ba0780e42e53f16db51cd10a36a6d98943fae`. Its
isolated same-package Go probe passed 610,722 exact checks. This includes all
475,254 uppercase method words of lengths one through four and target-byte
domains through two suffix octets. The bounded SAT model passed nine canonical
method/target-width layouts, 16 framing and guard controls, and six `MaxInt`
capacity-boundary queries for method widths three and four. Weakened controls
provide SAT witnesses. The proof is finite and allocation-guard scoped. It
does not establish arbitrary-length parser equivalence.

HWEB33 parses and encodes one exact HTTP/1.0 request line. The method is
`GET`, `HEAD`, or `POST`. The target is a nonempty absolute path over the
profile's restricted ASCII alphabet. The grammar requires single spaces and
terminal CRLF. Parsed strings own their contents independently of the input
slice, and encoding returns fresh bytes. Invalid inputs return the stable
`ErrInvalidHTTP10RequestLine` sentinel. The contract and shared vectors are
[`HWEB33`](../../../../specs/HWEB33-http10-request-line-go.md) and
[`historical-web-http10-request-line-v1`](../../../../specs/fixtures/historical-web-http10-request-line-v1/vectors.json).
This line-only profile follows RFC 1945 §5.1 and does not parse headers or
bodies. The source-level proof checks finite method, target, framing, and
capacity-guard domains only.

## HWEB34 HTTP/1.0 status line

The HWEB34 parser source is commit `cefa0ffa`, SHA-256
`8f45680bafd78aa51568dd6045e3e18ebca7fcf26453308cd3b2e2aa2e480e35`.
Pinned Go 1.26.1 `BUILD`, race tests, and `go vet` passed. Package coverage was
96.9%. Validation and parsing had 100% coverage. Encoding had 92.3%, with only
the defensive `MaxInt` capacity guard unexecuted. The shared fixture contains
14 accepted, 22 invalid-wire, 6 invalid-status, and 7 invalid-reason rows.

Reproduce from this package directory with pinned Go 1.26.1 on `PATH`:

```sh
bash -e BUILD
```

Finite native checks cover all 1,000 three-digit status spellings, 65,793
reason byte strings of lengths zero through two, 3,840 structural-octet
mutations, 262,144 adjacent-byte seam pairs, truncation and suffix cases, and
two generated 512-case properties. Stress coverage includes a 65,536-byte
reason. The two HWEB34 coverage-guided fuzz targets each ran 2,500 iterations.
Windows amd64 cross-compilation passed.

The package parity runner compared 70,669 lines against Python HWEB23 and an
independent byte oracle. A separate independent comparison checked 147,618
cross-language inputs, with 105,935 accepted, and confirmed output ownership.
The full Go suite and vet also passed on the complete HWEB33 overlay. The
projected fixture-only Python and Go route selected exactly the historical-web
packages on Linux, macOS, and Windows.

The source-coupled proof and exact-helper runner passed in normal and optimized
Python modes with the pinned Go CDCL bridge. Run from this package directory:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_http10_go_status_line.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_http10_go_status_line.py
```

The runner pins parser source SHA-256
`8f45680bafd78aa51568dd6045e3e18ebca7fcf26453308cd3b2e2aa2e480e35`. Its
isolated same-package Go probe passed 3,034 checks, including all 1,000
three-digit status spellings and all 256 reason octets across helper and public
API representations. The Go CDCL models passed 18 status-line framing queries,
numeric range, narrowing and minimum-width controls, plus three `MaxInt`
reason-capacity boundary queries with weakened controls.

These checks cover finite code, reason-octet, framing, and allocation-boundary
domains. They do not establish arbitrary-length parser or encoder equivalence.

HWEB34 parses and encodes one exact HTTP/1.0 status line. It requires the
`HTTP/1.0` version spelling, one status/reason separator even for an empty
reason, three ASCII digits in the 100–599 range, and terminal CRLF. Reason
bytes preserve HT and `0x20`–`0xff` except DEL. Parsing returns a detached Go
string and encoding produces fresh bytes. The shared reference vectors and
contract are
[`HWEB34`](../../../../specs/HWEB34-http10-status-line-go.md) and
[`historical-web-http10-status-line-v1`](../../../../specs/fixtures/historical-web-http10-status-line-v1/vectors.json).
The profile follows RFC 1945 §§2.2 and 6.1–6.1.1.

## HWEB35 HTTP/1.0 header field line

The native receipt is for commit `ab9cce502`. The parser source SHA-256 is
`eb433e855a563c66998680ae8d707f4b928b7b2aaa670b0cf951dcb83461f85e`.
Pinned Go `BUILD`, race tests, and `go vet` passed. Package coverage was 97%.
The name, parser, and shared value validator had 100% coverage. Windows amd64
cross-compilation passed. This was not a native Windows run.

Reproduce the Go checks from this package directory with the pinned Go
toolchain on `PATH`:

```sh
bash -e BUILD
```

The suite replays 15 positive and 33 negative HWEB29 fixture rows. Finite
checks cover all 256 single-octet names and values, all 65,536 two-octet name
and value pairs, first-colon behavior, 15 truncations, 768 structural edits,
and 512 raw plus 512 constructive properties. A 100,000-byte field checks
ownership and byte preservation. The two HWEB35 coverage-guided fuzz targets
each ran 2,500 iterations.

The reproducible Go/Python/oracle parity runner is part of `BUILD`. Its 131,632
cases agreed on acceptance and exact field bytes. An independent comparison
checked 143,874 wires, with 61,006 accepted and exact fields matching. It also
confirmed detached result ownership after the caller mutates the input.

The source-pinned proof passed in normal and optimized Python modes. Run with
the pinned Go and Python executables from this package directory:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_http10_go_header_field_line.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_http10_go_header_field_line.py
```

The runner pins the HWEB35 parser and HWEB34 value predicate. Its exact-source
Go probe passed 1,573 checks. Bounded SAT passed 12 line-layout and guard
queries, three minimum-width queries, and six token/value byte-class queries
with weakened controls. The modeled name lengths are 1–3 bytes and value
lengths 0–2 bytes. This is finite evidence, not arbitrary-length parser
equivalence.

The full pinned Go overlay and `go vet` passed. The fixture-only projected
route selected exactly the Python and Go historical-web packages on Linux,
macOS, and Windows.

HWEB35 parses one complete `field-name:value CRLF` line using HWEB29's token
and value-octet rules. It preserves original name spelling and opaque value
bytes, including whitespace, HT, high octets, and additional colons. The
parser returns detached Go strings and leaves the input slice unchanged. It
returns a zero result with `ErrInvalidHTTP10HeaderFieldLine` on refusal. It has
no encoder and does not interpret fields or process a header block. The
contract and shared vectors are
[`HWEB35`](../../../../specs/HWEB35-http10-header-field-line-go.md) and
[`historical-web-http10-header-field-line-v1`](../../../../specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json).
The profile follows RFC 1945 §§2.2 and 4.2.

## HWEB36 HTTP/1.0 header block

The native receipt is for commit `73636a15`. The parser source SHA-256 is
`8220fe7e95fa6d5c95450ee7847027f0bcb0659eae3da49125167556a680d499`. Pinned
Go `BUILD`, race tests, and `go vet` passed. Package coverage was 97.1%, with
100% coverage of the HWEB36 parser. Windows amd64 cross-compilation passed.
This was not a native Windows run.

Run the package checks with `bash -e BUILD` from the package directory and the
pinned Go toolchain on `PATH`.

The suite replays 12 positive and 24 negative canonical rows. Finite checks
include 37,449 marker histories, all 256 value octets, 512 terminator edits,
65,536 two-byte endings, 15 truncations, and 512 raw plus 512 constructive
properties. Stress coverage includes 20,000 ordered fields and ownership
checks. The two HWEB36 coverage-guided fuzz targets each ran 2,500 iterations.
The reproducible Go/Python/oracle parity runner compared 71,021 cases. An
independent comparison checked 185,349 inputs, with 4,260 accepted, and a
20,000-field repeated-name case.

The source-pinned proof passed in normal and optimized Python modes. Run from
the package directory with the pinned Go and Python executables:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_http10_go_header_block.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_http10_go_header_block.py
```

The runner source SHA-256 is
`e9488813a838057a201371700356e0cabf8ed1a0f0221afd0c785bc41898453d`. It pins
HWEB36, HWEB35, and HWEB34 source hashes. In each Python mode, its exact Go API
probe passed 283 checks. The bounded structural model passed 10 fixed and
symbolic queries over four abstract event slots, with weakened controls.

Its arithmetic model runs nine queries at each signed Go `int` width, 32 and
64 bits. It encodes nonnegative `cursor`, `remaining`, and successful `Index`
`relative` values, plus the separate negative search-miss case. The slice
invariant is represented as `len = cursor + remaining` with carry excluded.
Queries show that the source guard and the successful two-byte `Index` range
contract each exclude overflow (UNSAT). The reduced inequality
`relative + 2 > remaining` is also UNSAT. The model encodes
`lineEnd = cursor + relative` and `nextCursor = lineEnd + 2` as separate
bit-vector additions, then checks both carry bits, that `lineEnd` does not
precede `cursor`, and that `nextCursor` makes progress. With both additions
nonwrapping, substituting `len = cursor + remaining` and
`nextCursor = cursor + relative + 2` cancels the common `cursor`. The
`nextCursor > len` counterexample reduces to `relative + 2 > remaining`.

At each width, `cursor = MaxInt - 2`, `remaining = 2`, and `relative = 0`
produce `len = nextCursor = MaxInt` (SAT). A short-tail row is rejected by the
source guard (UNSAT). The synthetic Index-contract-relaxed
control removes both the source guard and the successful-Index range contract,
then admits `cursor = MaxInt - 1`, `remaining = 1`, `relative = 0` as an
overflow witness (SAT). These 18 fixed-width queries support the checked
arithmetic cases and bounded relation above. The result is scoped to these
fixed-width arithmetic models and the four-slot structural model.

The full pinned Go overlay and `go vet` passed. The exact fixture-only shared
route selected Python and Go on Linux, macOS, and Windows. HWEB36 consumes
HWEB35 field lines, retains order and duplicates, and accepts only the complete
block ending at its one empty CRLF line. It does not interpret fields or parse
a body. See [HWEB36](../../../../specs/HWEB36-http10-header-block-go.md) and
[the HWEB30 canonical byte vectors](../../../../specs/fixtures/historical-web-http10-header-block-v1/vectors.json).

## HWEB37 HTTP/1.0 response head

The native receipt is for commit `d48ab671`. The parser source SHA-256 is
`fc3798c695a4400d8dfe9f9d18eede82059650eb1caf6e0bfa91e2ab606ecc32`. Pinned
Go `BUILD`, race tests, and `go vet` passed. Package coverage was 97.2%, with
100% coverage of the HWEB37 parser. Windows amd64 cross-compilation passed.

Run the package checks with `bash -e BUILD` from the Go package directory and
the pinned Go toolchain on `PATH`.

The suite replays 10 positive and 25 negative canonical rows plus six static
type cases. Finite checks cover 5,000 status-by-header-block combinations,
512 raw plus 512 composed seam cases, and 256 suffix bytes. Stress cases
include a 65,536-byte reason and 10,000 header fields. The two HWEB37
coverage-guided fuzz targets completed 2,513 raw and 2,500 composed executions
in this run. The reproducible Go/Python/oracle parity runner compared 6,315
cases. An independent comparison checked 144,779 cross-language inputs, with
105,900 accepted, including long reason and header cases and ownership checks.

The source-pinned proof passed in normal and optimized Python modes with the
pinned Go CDCL bridge. Run from the package directory:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_http10_go_response_head.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_http10_go_response_head.py
```

The verifier SHA-256 is
`7244380f2713ff11481283c310364838543d249a1d73e7635231dbce7d2aef19`. It pins
HWEB37, HWEB36, HWEB35, HWEB34, and the authenticated HWEB36 arithmetic helper.
Its exact Go API probe passed 288 checks. The bounded composition model passed
nine queries over four slots, treating STATUS and BLOCK as already-validated
atoms.

The signed-Go-int arithmetic model passed 14 queries, seven at each of 32 and
64 bits. Its subtraction model checks the source guard against borrow and a
`statusEnd` beyond `len - 2`, which excludes both addition carry and a computed
end beyond `len`. A separate addition comparator checks that a successful
two-byte `bytes.Index` range implies the source guard. The model includes the
exact `MaxInt` boundary, the negative search-miss case, and a positive witness
from a synthetic control that deliberately relaxes both the source guard and
the successful-`Index` contract. These are fixed-width arithmetic checks over
the modeled domains.

The full pinned Go overlay and `go vet` passed. The exact fixture-only route
selected Python and Go on Linux, macOS, and Windows. HWEB37 requires one status
line followed by HWEB36's complete header block. It returns no body and has no
encoder or metadata interpretation. The contract and HWEB31 canonical byte
vectors are [HWEB37](../../../../specs/HWEB37-http10-response-head-go.md) and
[historical-web-http10-response-head-v1](../../../../specs/fixtures/historical-web-http10-response-head-v1/vectors.json).

## HWEB39 HTTP/1.0 Content-Length value

The parser source SHA-256 is
`a38c28539c4691cb0fc4ae2af377bc1b0eddac9856bf9efe3ffadb1f8acf93e8`. Native
checks passed at commit `7b6eee86f0`: pinned Go `BUILD`, race tests, and
`go vet`. Package coverage was 97.3%, with 100% coverage of the HWEB39 parser.
Windows amd64 cross-compilation passed. The Go package also executed under
Debian qemu-i386 on Linux/386.

Run the package suite with `GOTOOLCHAIN=local bash -e BUILD` from the Go
package directory using pinned Go 1.26.1.

The suite checks 10 positive and 17 negative fixture cases, all 256 single
bytes, all 65,536 two-byte combinations, 11,110 digit words of lengths one
through four, 4,096 seeded arbitrary inputs, and 10,000 constructed four-digit
values. It also checks boundary substitutions, mutation guards, a 100,000-byte
value, and two 2,500-iteration coverage-guided fuzz targets. The reproducible
Go/Python/oracle parity runner compared 85,301 cases.

An independent exact-source comparison on Linux/amd64 and emulated Linux/386
checked 173,684 inputs against Python and a separate regex/decimal oracle, with
3,799 accepted, in normal and optimized Python modes. It included a
250,000-byte leading-zero case. Windows amd64 was cross-compiled only.

The source-pinned proof passed in normal and optimized Python 3.13.17 modes
with Go 1.26.1. From the Go package directory, run:

```sh
HWEB_GO=/path/to/pinned/go/bin/go GOTOOLCHAIN=local python3 verification/sat_http10_go_content_length.py
HWEB_GO=/path/to/pinned/go/bin/go GOTOOLCHAIN=local python3 -O verification/sat_http10_go_content_length.py
```

The verifier pins the parser at the source SHA above. Its exact-source Go
probe passed 797 checks, including all ten final digits
after `q = floor(MaxInt64 / 10)`. It accepts digits 0–7 at that accumulator
and rejects 8–9, including `MaxInt64 + 1`. The verifier separately checks
that `MaxInt64 % 10` is 7 and that the source division threshold is `q` for
digits 0–7 and `q−1` for digits 8–9.

The SAT checks comprise nine byte-class queries, seven boundary and table
queries, and two full-width arithmetic miter queries. The finite table
enumerates the 30 pairs formed by `q−1`, `q`, and `q+1` with digits 0–9. Its
equality query is SAT and its mismatch query is UNSAT.

The full-width miter models every 63-bit nonnegative accumulator and a 4-bit
digit constrained to 0–9. It compares the source threshold with a 67-bit
`10A + digit` calculation. Since `MaxInt64 = 10q + 7`, the accepted threshold
is `A < q` or `A = q` with `digit ≤ 7`. The mismatch query is UNSAT, while a
control that omits the final-digit condition is SAT. This covers one
accumulator update. Its DIMACS input has 641 variables, 1,913 clauses, and
24,997 bytes, within the bridge's 64 KiB input bound. Native and independent
parser runs separately exercise long leading-zero and overflow strings.

The full pinned Go overlay and `go vet` passed across 16 packages. The
fixture-only route selected both `go/historical-web` and
`python/historical-web` overall and in Linux, macOS, and Windows overrides.
The Windows native-only `BUILD_windows` recipe was checked. See
[HWEB39](../../../../specs/HWEB39-http10-content-length-go.md) and the
[canonical vectors](../../../../specs/fixtures/historical-web-http10-content-length-v1/vectors.json)
for the ASCII digit grammar, SP/HT-only outer trimming, and signed 64-bit
teaching limit.
