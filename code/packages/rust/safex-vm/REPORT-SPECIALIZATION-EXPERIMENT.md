# Private report specialization — held experiment

This branch is **HELD**, without release readiness or a broad speed claim. Its
source checkpoint is `f156f627a8466fe034bd93b9d6d5dc7e42024af8`, repository tree
`46e73693a1e848910c5e008512288678900e0208`, based on main
`40bd392b4f67fb31944404b062a1cf8d62d88a33`. Independent review remains separate.

The private report choice omits only unreturned execution metadata. Dynamic
workspace comparison, logical Usage, input/result admission, live checks,
decode/work ordering and typed failures remain active. Reported, iteration and
trace paths collect reports. The [call-graph audit](evidence/report-specialization-20261228/CALLGRAPH.md)
enumerates consumers and routes.

The complete `bash -e BUILD` passed: 175 trace unit tests, all integrations and
14 documentation tests, 173 non-trace unit tests, and 11 non-trace bounded fuzz
tests with five existing long campaigns ignored. The five new tests comprise
four general tests and one trace-only test. The test file and its module wiring
were added together in the test-first commit; neither existed in the pinned
parent. The first new control failed against unchanged production before
implementation. Scoped fmt, all-target trace Clippy with `-D warnings`, frontend
compilation, Cargo inventory (71 names/1896 manifests), CI-S17, the scoped monkey
patching ratchet and lesson validation passed.

Two identically commanded, fresh direct-rustc native variants passed eight
public controls each. Their 1604 functional observations and 20 compile refusals
are byte-identical, including complete Usage, typed errors and returned receipts.
These native artifacts are separate from Cargo artifacts. Finite trace unit
coverage ran 173 tests, filtering two unchanged expensive ambiguity tests that
the full BUILD ran. Unique count-bearing rows before final inline test modules
were 6587/7093, including private test hooks; `checked.rs` was 620/685 and
`literal.rs` 64/64. Every added count-bearing production row was covered. This is
not branch coverage or a proof. The direct coverage build retained 297
`unexpected_cfgs` warnings from incomplete `--check-cfg` declarations; its tests
passed, and the separate Cargo Clippy check was warning-free.

The additional lexical capability analyzer remains **FAIL 32**. Its baseline and
candidate complete output is byte-identical. That is no waiver or clean package
or transitive capability certificate. No dependency, capability or default
backend change is present.

A coordinator-approved CPU0 B-A-A-B pair retained 9632 rows across 344 cells and
52.49 seconds of recorded run-stage wall time (child execution plus output
reading/parsing/grouping and bookkeeping). It covered all six result/usage/reported
APIs, tiny and long K1 inputs, and reference class/alternation controls. Long
result/usage scalar cells improved locally, but reported controls, tiny inputs
and reference-only paths include regressions. Same-control drift and broad
ranges also limit attribution. The candidate duplicates the scan body and grows
linked `.text` by 3644 bytes; metadata removal alone does not establish a useful
improvement. See the [full report](evidence/report-specialization-20261228/REPORT.md)
for medians, ranges, drift and code-generation observations.

The inert evidence directory retains compressed raw rows, manifests, source and
binary identities, commands, harness source as text, logs and source coverage
records. Its `MANIFEST.json` hashes retained files. Native binaries, rlibs,
source archives and raw binary profiles remain outside Git at their manifest
paths. This record is retention, not preregistration or a release certificate.
A distinct, independent main-based follow-up will retain one nongeneric scan
body and narrow optional metadata selection to the literal helper; it does not
inherit a performance conclusion from this held candidate.
