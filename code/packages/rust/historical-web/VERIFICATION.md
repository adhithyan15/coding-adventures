# Historical Web Rust verification receipt

The Rust integration suite in `tests/assurance.rs` replays every shared
`historical-web-v1/vectors.json` HTTP, HTML, and combined exchange entry. It
checks exact wire bytes and response strings, compares recursively rendered
arena trees against fixture JSON, and fails closed if a top-level fixture
category is missing. Tree integrity is checked independently with an iterative
walk for valid indices, reachability, single ownership, acyclicity, lowercase
tags, and unique recognized attributes.

The exhaustive HTTP framing oracle enumerates all octet payloads of lengths
zero through two with LF and CRLF endings: **131,586 pairs**. It decides
validity using its own prefix/framing/printable-ASCII rules and compares the
exact decoded address or rejection. A deterministic property loop checks 1,000
printable-address encode/parse round trips and response identity over 257
ASCII bodies. Regressions exercise quoted and valueless first-wins anchor
attributes, UTF-8 preservation, one-pass entity decoding, SGML-era omitted
`LI` ends, malformed unmatched ends, and 20,000-level hostile nesting followed
by arena destruction. A focused raw-text regression places a multibyte UTF-8
scalar at an unaligned search-window endpoint in both `xmp` and `listing`, then
checks exact body text and tokenization of the following elements.
Typed request and response errors are asserted from invalid public inputs, and
the document arena accessor is checked for both an existing root and an
out-of-range index.

The suite also invokes the repository's VER06 Rust fuzz engine with fixed
seeds and seed `0x485745423033`, 2,048 mutations per target, and a 256-byte
input cap. Every mutation in the mixed wire/markup campaign is checked against
the independent HTTP acceptance oracle, even when it has an invalid method
prefix. Every valid UTF-8 mutation is also parsed as markup; parser errors fail
the campaign because this profile recovers malformed markup. Invalid UTF-8
bytes remain in the HTTP domain and are not replacement-decoded into a
different markup input. A separate response target checks ASCII identity, and
the markup path checks the independent arena invariant. Reports are asserted
free of crashes, timeouts, and OOM outcomes.
These deterministic in-test campaigns are reproducible receipts, not claims of
native coverage or unbounded parser safety.

The HTTP admission SAT model is already maintained in
`code/packages/python/historical-web/verification/sat_http09.py` and delegates
to the repository Go CDCL solver. It proves three bounded UNSAT cases (address
lengths zero through two) with a SAT mutant control, then replays the same
131,586 public-parser cases. The Rust suite does not fork a second solver or
claim a Rust-specific SAT proof: its independent exhaustive oracle checks the
Rust export directly. SAT evidence is bounded and is not a DRAT certificate or
a source-level proof.

Run from this package directory with `cargo test -p
coding_adventures_historical_web`. No external network, filesystem, process,
or modern browser behavior is part of the crate contract.

## HWEB41 HTML 2.0 paragraph slice

The parser source SHA-256 is
`9ca0537edda3e69e6750833248e396e2395ed50fcce1bd74b01cf5ba3070c3d3`.
Pinned Rust 1.100.0 offline `BUILD` passed at commit
`83a251c2a8de870dabae42e1cfb5ea0effc57c7f` with 17 integration tests. Strict
all-target Clippy and rustfmt passed. LLVM coverage measured 98.23% regions,
99.03% lines, and 100% functions for the module.

Run the package build from this directory with the pinned Rust toolchain:

```sh
bash -e BUILD
```

The shared HWEB06 fixture replays nine positive and 12 negative vectors. The
bounded checks include 11,111 token histories, Unicode text, CRLF normalization,
one-pass entity decoding, atomic rejection, 30,000 flat paragraphs, and one MiB
of text. Two 512-case VER05 properties ran. The repository fuzz engine also
ran two 2,048-mutation campaigns with observed transition and byte-class edges.

An independent pinned Rust/HWEB06 Python/oracle comparison checked 13,640
inputs, with 1,434 accepted. It included 20,000 paragraphs and a 280,007-byte
paragraph. Accepted results matched exact arena shape and refusals matched
error kind.

The source-pinned proof passed in normal and optimized Python modes. Run from
the package directory with the pinned Go CDCL bridge available:

```sh
HWEB_GO=/path/to/pinned/go/bin/go python3 verification/sat_html2_paragraphs_1995_rust.py
HWEB_GO=/path/to/pinned/go/bin/go python3 -O verification/sat_html2_paragraphs_1995_rust.py
```

Proof commit `c64c891d8c6b6b85966384a11fc6a9dba8f158f6` pins the parser source
above and the HWEB06 fixture. Its exact-source Rust public API replay passed 37
focused checks covering arena structure and selected UTF-8, CRLF/entity,
truncated-tag, and panic-safety cases. The abstract three-state, five-event
model covers all 15 state/event pairs, five weakened controls, and six symbolic
queries. It models structural transitions only; the byte-level component and
text behavior is exercised by the public source probes and separate native
corpora.

The coordinator's 2026-11-10 nightly AddressSanitizer run passed all eight new
HWEB41 native tests. An isolated Miri scratch crate using the exact parser and
canonical fixture passed all nine positive and 12 negative vectors. The normal
package Miri harness reaches an upstream bootstrap stdout `fcntl` call that
Miri does not support, so the Miri result is limited to that isolated public
API replay.

After the HWEB40 rebase, the coordinator reran the locked Rust `BUILD`, strict
Clippy, rustfmt, and the source-pinned proof in normal and optimized Python
modes. The full Go overlay and vet passed across 16 packages. The exact
fixture-only route at `ef56e02741b8c6e58b3bf9d1068c17e1e94f395a` selected exactly
`go/historical-web`, `python/historical-web`, and `rust/historical-web` on
Linux, Darwin, and Windows, with no separate plan prerequisites.

The shared vectors are
[`historical-web-html2-paragraphs-v1`](../../../specs/fixtures/historical-web-html2-paragraphs-v1/vectors.json).
The profile contract is [HWEB41](../../../specs/HWEB41-html2-paragraphs-rust.md),
which narrows HWEB06 to text-only P/H1 elements in the flat arena.
