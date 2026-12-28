# P0d fixed-width choice qualification

This records finite CPU Boolean/selected-span qualification for the explicit
`pomsky-v0.12.0-p0d-fixed-width-choice-cpu` profile. Production source and generated
tables are byte-identical to independently reviewed
`c2c65eb2556c08951c16ba50fb7f92c437690cb8` (tree
`cfa29d32678610c39be1beb4b77067efb53edfc8`). Later Rust changes add only owned
unit/integration evidence. The final source/test checkpoint and exact hashes are
recorded in the [source-line manifest](evidence/p0d-source-lines/manifest.json).
The [qualification manifest](evidence/p0d-qualification/MANIFEST.json) retains
the red/green controls, final build/policy logs and production preservation proof.

The stack starts at qualified P0c `5621a6ba9f124fba47bc88ed97d2c09702489691`.
Normal main integration `39f1b76bfda9a94e257852b9183d40bb9d7d67b6` incorporates
`e0054da88956eb5b387598ad11d55a3140148d0b`. Actual add/add conflicts were resolved
only after verifying that their main blobs equal the final P0a/squash blobs;
the complete P0c package and grammar subtrees were preserved. This was a normal
merge, with no speculative squash bridge. The qualification record retains the
per-path proof. Releasing on different parents requires the repository's
parent-first integration, checks and exact-tree review again.

The later [merged-parent record](P0D-RESTACK-QUALIFICATION.md) preserves these
source/reference/coverage observations and records fresh affected-package checks.
Inventory counts below describe the original qualification, not that later run.

## Contracts and independent controls

Legacy P0a/P0c entry points, grammar pairs, defaults and CR behavior remain
unchanged. New explicit groups/choices retain source byte ranges. Every arm has
equal positive UTF-8 byte width; no Cartesian language expansion occurs. CR in
decoded literal/class data, including range interiors, is deliberately refused
in this new profile. Trivia is not matching data. Every compile still enters
the checked VM, including its complete expression and runtime budgets.

Global source/class/work, depth/per-choice/aggregate-arm, semantic node/storage
and candidate IR node/edge/data limits remain separate. Independent review
found and corrected a bounded allocation-order gap: remaining emission work
was charged after reserving IR storage. The retained red control combines a
15-unit budget for the hand-priced 16-unit literal with owned IR/edge storage
refusal. Complete emission work is now prepaid before allocation, without
double billing or increasing limits. The green control retains the same exact
16-unit price and first-refusal ordering. Public diagnostic phases now identify
Admission, Decoding and Lowering truthfully. No mandatory core check was removed.

Owned tests exercise malformed returned CST shapes, source ordinals/ranges,
refused semantic/range/arena/edge storage, wrong union/scope/dropped arm, omitted
global guards, arithmetic refusal, whole-IR rechecking and adjacent resource
limits. They edit owned values or select private test-only parameters; they do
not patch providers, globals, process state or allocators. Their finite results
are not a proof that every possible composition or failure is covered.

## Reference evidence

The common 21 Pomsky source/model trees and 9,546 scope/text cells are byte-exact
projections of the separately authored, pre-frozen SAFEX31 experiment. The common
Pomsky/Rosie raw audit covered 19,092 combined cells; the Rosie half is not extra
Pomsky profile coverage. The complete common source/protocol evidence is retained
at [the independently reviewed reference checkpoint](https://github.com/adhithyan15/coding-adventures/tree/63a02cbfccfe8d3eca3196b55cb6eb2b5887307f/code/specs/evidence/safex-fixed-width-choice).

The separate [Unicode supplement](evidence/p0d-unicode-reference/MANIFEST.json)
retains 12 independently authored positive patterns / 5,454 cells, all 84 raw
request/response files, original inputs/observations, executed sources and the
independent raw audit. Equal byte/different scalar widths, nested groups and
continuations agree with the pinned official compiler's unchanged Rust-flavor
output, the separate regex 1.13.1 matcher and the authored model. Two unequal-byte
controls compiled upstream and generated regex successfully, with **zero matching
queries**; P0d returns typed profile refusals. They are not no-match observations.

Thus P0d checks 33 positive source patterns / 15,000 reference cells, counting
each cell once across its matching/model stages. Additional independent ASCII
membership tests cover 16,256 finite cells, and a 13-case syntax ledger binds
selected pinned sources, generated projections and authored original ranges.
Tests never execute an external compiler/matcher. No native executable, source
archive or dependency grant is shipped. Recorded tool identities and bounded
process controls do not establish complete loader authenticity or a filesystem/
network sandbox. These synthetic inputs do not estimate usage coverage or
establish full-language compatibility.

## Functional and source-line results

Complete package BUILD passed **57 tests/doctests**, including all legacy parity
tests. Scoped fmt, all-target Clippy with `-D warnings`, shipping-library check,
Cargo dependency inventory, CI-S17, monkey-patch policy and lessons checks pass.
Cargo remains 71 approved names / 1,897 manifests, with the existing narrowly
scoped language-only test exception unchanged. Direct package capability
analysis passes; its four dependencies remain explicitly unanalyzed G-1 gaps.
This is not a transitive capability certificate or a waiver of those gaps.

One isolated native unit binary ran 32 tests with Rust 1.100.0, coverage
instrumentation, package opt-level 2, debug info 0, debug assertions and overflow
checks enabled, one Cargo job and no incremental compilation. Source, native
binary, original raw profile, compiler/tool and command identities are retained.
The compiler/Cargo inventory was captured after qualification and is labeled as
such; it is not an independent attestation of the full dynamic loader closure.
LLVM emitted no diagnostic stderr. Selected file metrics are:

| Source | LLVM file lines | Covered | Unique annotated rows |
| --- | ---: | ---: | ---: |
| `choices.rs` | 786/809 | 97.16% | 768/782 |
| `lib.rs` | 497/497 | 100% | 486/486 |
| `cpu.rs` | 244/247 | 98.79% | 234/236 |
| `classes.rs` | 307/319 | 96.24% | 302/312 |

LLVM file metrics and unique annotated source rows are distinct overlapping
function/closure measurements. Full functions, instantiations and regions are
retained too: choices has 66/74 functions, 73/82 instantiations and 790/869
regions. This is not branch coverage. Interleaved owned `cfg(test)` hooks are
included; `lib.rs` also contains inline unit bodies. Separate test modules and
integration files are excluded from the selected source metrics. The earlier
30-unit 90.85% choice diagnostic remains outside Git with its native/profile/
source/export identities. Additional meaningful public diagnostic and owned
ledger controls produced this final diagnostic; production source did not change.

The reporting-only finalizer excludes a previous manifest self-entry from its
reused member inventory. Original native/profile/source bytes, counters and
reports were not rerun or rewritten to repair that metadata retention error.

## IR shape and scope of conclusions

A retained host-only static probe compares source `("a" | "b")` with separately
built direct-literal choice IR under AtStart. Both return no match on empty
input. The source-preserving shape emits Assert/Split/Char/Jmp/Char/Match and
uses steps 2 / peak threads 2 / workspace 640; the flat model emits Assert/Switch/
Match and uses 1 / 1 / 328. Compiler source confirms that trie partition currently
recognizes direct Literal children. This is validated VM instruction inspection
and logical Usage, not native disassembly or timing. No frontend flattening was
introduced to trigger that optimization.

Semantic reference comparisons therefore cover Boolean/full spans with generous
common budgets. Exact resource-prefix tests separately use independently
authored fixed IR/program shapes. Neither equal languages nor passing finite
cases establishes equal cost across different IR shapes, hardware performance,
population ranking, universal safety or release approval. Native performance
optimization remains separate from this CPU frontend profile.
