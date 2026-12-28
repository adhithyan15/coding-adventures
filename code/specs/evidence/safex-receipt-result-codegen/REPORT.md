# Per-arm error propagation: targeted transformation did not occur

This is a static code-generation experiment, not a performance result or a
qualified source change. The held receipt experiment remains held. Neither new
benchmark executable was run, and no new native timing or Callgrind campaign was
performed. The candidate will not be advanced for release on this evidence.

Specification `7ba44cc14be6f85b8a69bd0ad5f97fd0b359eda1` preceded extraction and
build. Both source snapshots came from immutable production checkpoint
`30f2fb933ebdf39b1b0b2dfc53cc26c3ca5c069c`; the candidate changes only
`src/checked.rs` by moving the same `?` into each existing reporting arm. The
patch, source inventories, compiler hash/version, unchanged benchmark hash and
all linked dependency hashes are in `prepared.json`. `build-manifest.json`
records identical command structure and the retained outputs. Setup tools and
the offline comparator have separate identities. These inventories do not
attest the complete toolchain or loader.

The fresh control benchmark is byte-identical to the previous entry-boundary
experiment's benchmark. Its rlib archive is different: an additional
member-by-member comparison finds identical member names and 17 identical
object members, with `lib.rmeta` alone different. No cause is inferred for that
metadata difference; the archive is not represented as byte-identical.

The two fresh executables have the following observations:

| Function | Control size | Candidate size | Address and raw instruction bytes |
| --- | ---: | ---: | --- |
| CheckedPattern::scan | 3,156 | 3,160 | Changed bytes; same start address |
| literal::run_recorded | 892 | 892 | Identical |
| literal::run_unreported | 818 | 818 | Identical |
| vm::workspace_bytes | 733 | 733 | Identical |

The scanner is therefore **not** identical code. Register allocation and other
reference-path instructions changed too. Its frame reservation remains `0x538`,
and its literal-call result slot remains `rsp+0x2f0`. Both reporting arms still
join at one result-handling block. In the candidate, the block at `0x1ad2d1`
reads the result discriminant and payload, checks the error case, then reads
the third word at `rsp+0x308` and copies the payload from `rsp+0xb0` to
`rsp+0x90` **before** testing Option presence at `0x1ad321`. The control has the
corresponding copy to `rsp+0xa0` before its test at `0x1ad31a`. The intended
removal of that materialization did not happen. The candidate also loads the
output pointer before the Option test; no total instruction or latency gain is
claimed from the changed predicate or register assignment.

Full disassembly and narrow hot-function extracts are retained alongside the
native artifacts. The compact repository bundle includes all four hot-function
extracts, compressed symbol output and source snapshots. It binds the locally
retained full disassembly by hash and path; continued availability outside this
environment is not promised. `comparison.json` derives function bytes from ELF64 sections
and pinned symbol output; byte equality for the three unchanged helpers does
not depend on address normalization. The comparator checks every recorded build
output hash and tool identities before interpreting the binary. It does not
prove semantic equivalence of the changed scanner. No functional/budget tests,
coverage or full BUILD qualification were run for this extracted candidate.

Further timing would not test the proposed removal, since that removal failed.
This experiment is stopped as a negative result about this source transform and
compiler configuration. Future work must start from a separately stated
hypothesis; these observations neither establish that receipts are inherently
expensive nor support removing safety checks or requested reporting.
