# Optional literal reports — held qualification

Source `bdf6f657dd3f8be9e4e6f21702edc8ede6525269` (tree
`16536daf582dd184345f6afe08b7c36a742e5dd4`) is functionally qualified and
independently source-reviewed, but **HELD for performance**. It is independently
based on main `d003dc92549a7cffe21e8d4f7d66ed39441020f6`, without ancestry from
the held generic-scan experiment. The VM, bootstrap and workspace Cargo objects
at that parent exactly match experiment baseline
`40bd392b4f67fb31944404b062a1cf8d62d88a33`.

A private `LiteralReporting::{Record,Omit}` choice affects only unreturned bulk
metadata. One nongeneric scan body retains conservative Reference entry.
Workspace recomputation/comparison, Usage, all admissions, live checks, ordered
charges and first typed failures remain active. Required returned reports stay
truthful; no cache, forced inline, length shortcut, default, dependency or
capability change is present. The independent source review binds exact blobs
and the complete call graph.

All `bash -e BUILD` commands passed: 175 trace units, all non-ignored integration
tests and 14 docs, 173 nontrace units, and final bounded fuzz 11 pass / five
existing long campaigns ignored. Scoped fmt, all-target trace Clippy with
`-D warnings`, regex/lang compilation, Cargo inventory (71 names/1896 manifests),
CI-S17 and scoped monkey-patching policy passed. Native variants each passed
eight public controls; 1604 observations and 20 compile refusals are
byte-identical, including results, Usage, typed errors and returned receipts.

Clean source coverage ran 173 trace units, filtering two unchanged expensive
ambiguity tests that full BUILD ran. Compiler diagnostics were empty. Independent
reconstruction verified all 36 source files: 6646/7152 unique count-bearing rows
before final inline test modules, including private hooks. `checked.rs` was
676/741 and `literal.rs` 67/67. New reporting selection and loop behavior is
covered. Reflowed, unchanged `each_match` refusal rows 939–942 remain uncovered;
there is no blanket added-hunk, branch or proof claim. Original profiles, binary,
source and manifest identities remain unchanged after the independent audit.

The additional capability analyzer remains **FAIL 32**, with byte-identical
baseline/current complete output. This is no waiver or clean package/transitive
capability certificate.

A coordinated CPU0 B-A-A-B pair retained 9632 rows across 344 cells. Independent
audit verified completeness, all 462 artifact hashes and every median, range,
per-run median and ratio. Some long-hit result/usage cells improved locally, but
97 cells had higher helper medians; 28 had both helper process medians above both
control process medians. Several tiny regressions repeat across runs, while
large same-control drift limits broader attribution. The source remains held;
no aggregate speedup, significance or engine-rank claim follows.

Code generation contains one scan body and only 252 bytes of linked text growth,
compared with the earlier experiment's 3644 bytes. This does not establish
latency. A separate clock-free Callgrind harness will investigate instruction
references and explicitly modeled branch/cache events. It will preserve the
runtime source and timed artifacts; modeled events cannot establish hardware
misprediction or wall latency.

The [report and full regression inventory](evidence/report-helper-only-20261228/REPORT.md)
retain all cells, ranges, drift and limits. Inert evidence includes independent
audit scripts/reports, command/source identities, logs, harness source as text
and compressed raw records, hashed by `MANIFEST.json`. Native binaries, rlibs,
source archives and binary profiles remain outside Git at their bound paths.
Timing fields distinguish child-stage work from run-stage work that also
includes JSON grouping; neither is a native-process-only time measurement.
This checkpoint is not Ready and has no PR or release acceptance.
