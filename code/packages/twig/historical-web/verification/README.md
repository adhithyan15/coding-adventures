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
`code/packages/rust/historical-web-twig/tests/hweb24_http09.rs` includes the
committed Twig module, batches inputs at 64 cases to bound generated source and
VM allocations, and compares tagged outputs with an independent Rust oracle
using Twig's
structural equality. The VM returns only a scalar sentinel to the host, so the
runner does not walk Twig heap lists. It enumerates all
65,793 address byte sequences of lengths zero through two, parsing each under
LF and CRLF and checking its encoder result, for 131,586 frames total. It also
enumerates all 65,793 body sequences of lengths zero through two over all
octets; the oracle accepts bytes through 0x7f and rejects higher values. Run
the ordinary test from `code/packages/rust` with:

```sh
cargo +1.100.0 test --locked -p historical-web-twig
```

Run the ignored exhaustive test from the same workspace directory with:

```sh
cargo +1.100.0 test --locked -p historical-web-twig --test hweb24_http09 exhaustive_short_domains -- --ignored --exact
```

Two exhaustive native runs passed in the former `twig-vm` test target: one
completed with 1 passed in 361.98 s and a measured rerun in 299.10 s. The test
was first committed at `4b4d3bfa178fa9e03f221fb4167b20e41d569d28` and moved
byte-for-byte into the dedicated host. Its source SHA-256 is
`1ea69078abe60f6a6cd50736f7064ecde38bed0afc237abac66067fa6ec0d838`; its
`include_str!` resolved the module at the exact committed runtime source above.

Python `resource.getrusage(RUSAGE_CHILDREN)` measured peak Linux child RSS at
214,824 KiB around the latter test executable. This is one observed run
measurement, not a bound on memory use.

## Targeted Miri evidence from the former location

Before the test moved, one targeted Miri run exercised only
`shared_hweb00_http_vectors_replay_through_twigvm` in the former
`twig-vm/tests/hweb24_http09.rs` location. From `code/packages/rust`, the exact
command was:

```sh
MIRIFLAGS=-Zmiri-ignore-leaks CARGO_INCREMENTAL=0 RUST_BACKTRACE=1 cargo +nightly-2026-11-10 miri test --locked -p twig-vm --test hweb24_http09 shared_hweb00_http_vectors_replay_through_twigvm -- --exact
```

It passed 1 test, filtered 3, in 4,238.22 s (about 71 minutes), with an
existing integer-to-pointer warning. The test and Twig-source bytes match the
SHA-256 values above. This records that targeted test only; it is not a result
from the canonical `code/scripts/miri-twig-vm.sh` suite or a Miri run of the
dedicated host package. The test moved because its measured shared-vector
replay takes about 71 minutes under targeted Miri, and recurring interpreter
checks should retain that scope outside the canonical `twig-vm` Miri run.

The canonical TwigVM Miri script remains separately runnable with
`bash code/scripts/miri-twig-vm.sh`; this receipt makes no result claim for it.
