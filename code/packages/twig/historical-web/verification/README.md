# HWEB24 bounded verification

The module under test is the committed Twig source at
`code/packages/twig/historical-web/http09.tw` from runtime commit
`97acd41d9086cf8bcf7d26554b37a5fdd6ec5597` (source SHA-256
`ed65f141ccaf13a60321949be5946714827144ccaa4f7649f099e1d0754bedba`). The
optional Rust integration test described below executes that source through
`TwigVM::run`; it compares outputs with an independent oracle. It covers the
full short request framing domain (65,793 address sequences under each LF and
CRLF terminator, 131,586 frames total) and the bounded short response byte
domain (65,793 body sequences). This is finite evidence for that source and
domain, not an unbounded proof of Twig execution.

The SAT script is a separate model of the HWEB24 contract. The octet model
uses 8-bit values and compares address admission (0x21 through 0x7e) with a
separate exclusion-of-outside-intervals formulation; response admission
(0x00 through 0x7f) is compared with the high-bit-clear rule. Legal values are
SAT, boundary-admitted counterexamples are UNSAT, and a weakened address rule
that drops the lower bound has a NUL SAT witness. The framing model restricts
address lengths to 0 through 3 and models the accepted 1- or 2-byte address
range with an independent finite membership rule. Its ending model uses two
independent 8-bit octets constrained to LF (`0x0a`) and optional CR (`0x0d`),
with a presence selector for that CR. LF and CRLF witnesses are SAT, requiring
an accepted request with a non-LF final octet is UNSAT, and removing the
final-LF guard admits a wrong-ending SAT witness. An admission/model
disagreement query and over-cap acceptance are UNSAT; removing the
nonempty-address guard also yields a SAT witness. This framing model checks the
short address-length and final ending octets; it does not encode the GET
prefix, the positions of other wire bytes, or the source's recursive list
traversal. The SAT model is specification-level and does not encode the Twig
source; the integration replay provides source-linked finite evidence.

Before solving, the script checks the Twig module against the SHA-256 above, so
the receipt stops if the source changes.

Run the model from the repository root with:

```sh
python3 code/packages/twig/historical-web/verification/sat_http09_bounded.py
```

It calls the repository Go CDCL bridge in
`code/packages/python/historical-web/verification/go_sat`. Set `HWEB_GO` to a
Go executable when the default `go` on PATH is not the Go toolchain. The
explicit integration test at
`code/packages/rust/twig-vm/tests/hweb24_http09.rs` includes the committed Twig
module, batches inputs at 64 cases to bound generated source and VM allocations,
and compares tagged outputs with an independent Rust oracle using Twig's
structural equality. The VM returns only a scalar sentinel to the host, so the
runner does not walk Twig heap lists. It enumerates all
65,793 address byte sequences of lengths zero through two, parsing each under
LF and CRLF and checking its encoder result, for 131,586 frames total. It also
enumerates all 65,793 body sequences of lengths zero through two over all
octets; the oracle accepts bytes through 0x7f and rejects higher values. Run
the ignored exhaustive test from `code/packages/rust` with:

```sh
CARGO_TARGET_DIR=/tmp/hweb24-twig-target cargo +1.100.0 test --locked -p twig-vm --test hweb24_http09 exhaustive_short_domains -- --ignored --exact
```

The final run passed: `exhaustive_short_domains` completed with 1 passed in
361.98 s. The test is committed at `4b4d3bfa178fa9e03f221fb4167b20e41d569d28`
with source SHA-256
`1ea69078abe60f6a6cd50736f7064ecde38bed0afc237abac66067fa6ec0d838`; its
`include_str!` resolved the module at the exact committed runtime source above.

A measured rerun of that same compiled test and source also passed with 1
passed in 299.10 s. Python `resource.getrusage(RUSAGE_CHILDREN)` measured peak
Linux child RSS at 214,824 KiB around the test executable. This is one observed
run measurement, not a bound on memory use.

The regular Twig VM suite remains separately runnable with
`cargo test -p twig-vm`.
