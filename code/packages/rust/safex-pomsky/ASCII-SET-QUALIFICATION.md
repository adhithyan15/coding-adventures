# P0c positive ASCII set CPU qualification

This record is being completed on a child of the qualified P0b warehouse head.
No final Ready/release claim is made at this source checkpoint. P0a/P0b parents
must merge before this child can open a PR. The public P0a parse grammar stays
unchanged; the CPU profile is a deliberately finite ASCII-set extension.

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

## Pending source-bound local checks

Initial focused tests pass. Full BUILD, formatting/Clippy, capability/policy,
source-bound coverage and independent security review will be recorded against
an immutable source checkpoint. Existing capability dependency analysis gaps
remain explicit; no dependency or ambient-authority grant is added.

Semantic Atom/range buffers are built under source, item, range, decoded-byte
and work admission before the final IR-node count is checked. That node count
precedes allocation of the final Node arena and sequence links; it alone does
not bound earlier semantic allocations. The complete checked constructor remains
an independent global recheck after those frontend admission steps.
