# Streaming direct-literal trie pricing: qualification scope

This change removes the temporary word/other-arm partitions used solely to
price direct-literal tries during validation. Actual trie construction and
lowering remain unchanged. The conservative fee still counts duplicate words,
UTF-8 bytes and the existing logarithmic sorting allowance. Sequences and
captures remain opaque; the original whole-tree validation precedes indexed
arm access. No runtime budget, receipt or backend contract changes.

The changed production blobs are `trie.rs` at
`09aaaf47bc43085b15fb1b93171acc54037bd390` and `validate.rs` at
`424b4a9ac653052f493a5c313153dd9bf7f9bf19`.

## Finite functional evidence

The full VM BUILD at source tree
`b6261f92e37f1607a318275abe2033aff6332c3e` passed 178 trace unit tests,
214 trace integration/documentation cases, 177 non-trace unit tests and
11 non-trace fuzz cases. There were 14 ignored occurrences across these
runs. Pomsky and Rosie BUILD passed 57 and 48 cases respectively. These
counts describe the executed suites, rather than independent population
samples or coverage of either foreign language.

The added tests compare all 1,555 ordered lists of length zero through four
over a six-word alphabet with an independent retained partition/price model.
Duplicate, empty, NUL and multibyte words are included. Owned wrong-price
models must disagree on witnesses. Separate tests cover checked arithmetic,
exact mixed/opaque-arm fee boundaries and malformed-index/literal error order.
Finite comparisons and negative controls do not prove all possible inputs.

## Coverage and limits

The separately instrumented trace unit run selected 176 of 178 listed tests.
The two unchanged brute-force checker tests ran in the full functional BUILD
but were excluded from instrumentation. The 36 source-file annotations contain
6,604 covered unique count-bearing rows out of 7,108. This is source-line
coverage, not branch coverage or a formal safety proof.

All 13 added count-bearing production rows in `trie.rs` were covered; eight
of nine in `validate.rs` were covered. The uncovered validator row returns
`CompileLimit` if pricing or accumulated trie-step arithmetic overflows. Direct
helper overflow tests do not establish execution of that validator branch.
No universal unreachability claim is made. Physical allocator-exhaustion
outcomes cannot be equated after removing allocations.

No timings were collected for this change. Structural allocation removal is
not a latency result, a no-regression result or evidence of general regex
engine parity. This change adds no SIMD execution or foreign-language syntax.

## Shipping and analysis scope

Formatting, all-target trace Clippy, and shipping-library checks for the VM,
SafeX language, regex adapter, Pomsky and Rosie passed on the same source.
The Cargo inventory and existing test-only exception checks, CI-S17 policy,
VM-scoped monkey-patching policy and lesson validation passed. CI-S17 still
reports its seven existing allow-listed crates; these checks do not establish
that dependency boundaries have no capabilities. Pomsky and Rosie BUILD each retain four G-1
dependency-analysis findings; these remain unresolved.

The additional lexical capability analysis returned FAIL with 32 findings on
both the actual-main comparison and the candidate. Findings agree after source
coordinate normalization. This is an unchanged unresolved analysis result,
not a clean certificate or a new waiver.

## Combined current-main checks

After integrating the merged window-map omission, the two changed pricing
blobs above stayed byte-identical. The incoming lowering implementation and its
natural-module tests are identical to public main. Fresh combined checks passed
179 trace unit tests, 214 trace integration/documentation cases, 178 non-trace
unit tests and 11 non-trace fuzz cases. Four occurrences of the two unchanged
brute-force checker tests were filtered across the two feature modes; their
original full-BUILD results remain bound to the earlier source tree above.
There were 14 ignored occurrences. Pomsky and Rosie again passed 57 and
48 cases. Formatting, all-target trace Clippy and all five shipping libraries
passed on this combined source.

These are affected integration checks, with their explicit exclusions. The
full-BUILD and coverage figures above remain observations of their original
source tree. No new combined coverage percentage or single final full-BUILD
run is inferred. The incoming change's own evidence is recorded separately in
[the window-map qualification](WINDOW-MAP-QUALIFICATION.md).


## Deferred-peek main integration

After integrating public main `0bf9b36164f53e6a44bf97c06e97b29a2b24db89`,
the trie and validator source blobs above remain unchanged. The combined VM
source subtree is `d3b18ec315cff5b853ee9d5122323d682a58fd3c`. Incoming code is
exactly main; both independent README additions and incoming wording remain.
Fresh affected checks passed 188 trace unit tests, 214 trace integration and
documentation cases, 187 nontrace unit tests and 11 nontrace fuzz cases.
The same two unchanged brute-force checker cases were filtered in each unit
mode; there were 14 ignored occurrences. Pomsky and Rosie passed 57 and 48
cases. Formatting, all-target trace Clippy and all five shipping libraries
passed. Required dependency, CI-S17, scoped monkey-patching and lesson policies
passed; dependency inventory covered 71 approved names across 1,899 manifests.

Both frontend checks retain four G-1 dependency-analysis gaps each. Additional
lexical analysis returned FAIL32 on actual main and this combined source, with
findings equal after source-coordinate normalization. No waiver or clean
capability certificate is inferred. These are affected integration observations;
the earlier complete BUILD and coverage remain bound to their original source.
No new combined LLVM run, performance result or broader parity claim is made.
