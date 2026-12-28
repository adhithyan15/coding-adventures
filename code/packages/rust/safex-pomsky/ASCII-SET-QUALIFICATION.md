# P0c positive ASCII set CPU qualification

This finite CPU profile has been requalified on the verified merged P0b parent,
preserving the reviewed P0c source, tests, grammar and reference bytes. The
[merged-parent qualification](P0C-RESTACK-QUALIFICATION.md) records that later
integration separately from the original warehouse evidence below. Public P0a
parse grammar stays unchanged; P0c is a deliberately bounded positive ASCII-set
extension, not general Pomsky compatibility.

## Independent reference observations

The independent initial cases have SHA256
`6b9cc80027f764f53e7b16a948bc268f335db2b31a727d0f7cb1122308505dc0`.
Official Rust-flavor observations have SHA256
`f14a7e5789cfcf8c4a51e84a0c6246d063368a50c524828f84d94ed3707b7d41`.
Exact originals are retained as inert compressed reference evidence; the complete
projection in `fixtures/p0c-parity.json` has SHA256
`8d3d2428ae8f72c21aefdaf8d8ad927a43fa8b411e1ba03cb55a0a5605019432`.
The 154 patterns and 69,906
scope/text cells had zero initial raw-membership discrepancies. Offline Cargo
tests additionally compare the same cells with direct checked-VM translation,
a separately written membership interpreter, and the retained observations.
The separate native reference runner applies Rust regex 1.13.1 to the official
compiler output under explicit operation wrappers. These are repeated evidence stages, not additive
independent examples or general compatibility estimates.

An initial source-reading hypothesis predicted singleton CR normalization. The
frozen independent cases and actual official outputs disproved it. The complete
source explanation is `UnicodeSet::try_into_char`'s explicit CR exclusion, then
`RegexCharSet::codegen`'s direct singleton escaping path, which avoids the
`Regex::Literal` normalization loop. The corrected raw-membership test first
failed the draft, then passed after preserving CR. An owned wrong-normalization
control remains; independent cases and raw native observations were unchanged.

No official compiler or matcher runs inside the reusable library or tests.
Reference acquisition/execution is separately bounded host application work;
resource limits do not establish a filesystem/network sandbox. The chosen
Pomsky binary is an acquired official distribution, not a reproduced source
build; it uses the separately identified Rust regex 1.13.1 matcher rather than
claiming to execute the CLI's upstream test engine.

## Source-bound local qualification

Source checkpoint `386a356fb6d4cd3df671d19c0677f0fc552f3d13`, tree
`a6dfd1a650af86e9f8474236e1c6834db57489f7`, passed the complete package BUILD:
direct capability analysis, 21 unit tests, 4 independent set/model tests,
1 full class-reference test, 3 earlier literal parity tests, 3 grammar/ledger
tests and 2 doctests (34 tests total). Formatting and all-target Clippy with
warnings denied passed. The Cargo inventory bound to main
`40bd392b4f67fb31944404b062a1cf8d62d88a33` passed with 71 approved names across
1,897 manifests, CI-S17 passed with its seven unchanged native exceptions
materialized, package monkey-patch policy found zero findings and lessons passed.
No third-party name, dependency exception or capability grant was added.

Capability analysis passed this package's 9 source files/78,349 bytes, reporting
no unsafe/assembly/foreign-linkage/FFI. It explicitly leaves grammar-tools,
lexer, parser and safex-vm dependencies unanalyzed (G-1); this is not a whole-graph
certificate or waiver. Local builds use one job, no incremental compilation and
no debug information, retaining test opt-level 2/debug assertions/overflow checks.
Windows BUILD was not locally executed.

Clean isolated unit LLVM coverage is classes.rs at 307/319 lines (96.24%), 19/21
functions, 344/374 regions; cpu.rs at 244/247 lines (98.79%), 24/25 functions, 221/226
regions; lib.rs at 497/497 lines, 25/25 functions, 462/462 regions. Unique source-row
unions are 302/312, 234/236 and 486/486 respectively. All LLVM stderr is empty.
The report includes owned private fault logic; lib.rs also includes inline P0a
unit-test bodies. It excludes separate test files, generated tables and dependency
coverage and measures no branches. It is not a pure-production score or proof.
[Coverage artifacts](evidence/p0c-coverage/README.md) retain exact summaries,
regions/annotations, source/native/tool/profile bindings, a hash-frozen local
executable identity and check logs. The earlier multi-object development metric
is separately described rather than conflated with the isolated report.

Production source is byte-identical to independently reviewed checkpoint
`0c8395c935`; later source changes only add/move owned tests. Semantic Atom/range
buffers are built under source, item, range, decoded-byte and work admission
before the final IR-node count. That node count precedes final Node arena and
sequence-link allocation; it alone does not bound earlier semantic buffers.
The complete checked constructor remains an independent global recheck.

The separate compile-only supplement retains 22 controls across both frontends,
including 10 Pomsky sources with 30 raw compiler frames. Equal/reversed/wide
endpoints and empty class/member forms refuse upstream; negation, named/Unicode
classes, grouping and repetition compile upstream but remain outside P0c. No
text matching query was issued for these controls, and no refusal becomes a
negative match. They do not alter the original positive corpus or its 924 frames.
Complete provenance and inert host recipes are in
[reference evidence](evidence/p0c-reference/README.md). Independent final security
review and parent-first release ordering remain separate gates.


## Historical reference-tool limitation and offline correction

The executed shared collector v1 could classify a counterfactual nonzero Rosie
compile API failure as compiler refusal. The actual retained Rosie refusals are
all API status 0/handle 0 with nonempty diagnostics; every positive observation is API status 0.
Pomsky classification already requires JSON-schema/process-status agreement.
Frozen native observations, original collector bytes, projections and raw bundles
remain unchanged. The separately labeled future V2 source adds strict semantic
refusal validation and a destination-overwrite guard; it is not credited as the
producer of old data. Fourteen owned invalid controls and three actual frozen
refusal replays pass offline, with five shared fixture hashes unchanged. This
is a scoped pure-validator check, not a new native run, compatibility proof or
runtime-library change. Exact V1/V2/check/report identities and caveats are in
[reference evidence](evidence/p0c-reference/README.md).
