# VER33u — ADL-004a.7g B8 core-support publication plan

**Status:** Operational publication contract for the adopted finite inventory. It refines
[VER33i](VER33i-adl-004a-7g-core-support-manifest.md); it adds no adoption authority or new
approval prerequisite. This document does not claim that B8 is on `main`, admitted, signed, or
validated on a published prefix.

## 1. Purpose and state boundary

VER33 §5.2 and the authoritative backlog separately adopted the exact six-member inventory.
VER33i's three independent prerequisites remain: (1) approval of all six private member leaves
and their required tests, (2) approval of the manifest, and (3) approval of the separate dual
primary/backlog inventory adoption. This operational plan neither repeats nor waives those
approvals. Reviewed private preparation over the exact B7 bytes may proceed; stable combined
source publication requires the exact B7 parents on `main` and fresh checks against those
parents. Do not invent an additional `main`-landing gate for each internal build/check stage.

The publication target is one `adl-core-support.pif` appended after B7, with the exact 21
records and ABI already fixed by VER33 §5.2 and VER33i. It has six definitions and fifteen
theorems in group sizes `3/3/3/5/5/2`. The B8 profile is `adl-core-support 0.1`; it is not a
role pin, allow-list entry, signed authorization, or a general one-file-per-helper policy.
Preserve the original six ABI, binder-visibility, universe, argument-order, and equation
contracts. Do not extend the inventory or change the B7 files.

## 2. Immutable prefix and candidate identity

The seven physical B7 files, in order, and their SHA-256 digests are:

| File | SHA-256 |
|---|---|
| `prelude.pif` | `f8df112e5288c86e813d3794b65d3d50554304379071471c2ad7e87c406264c2` |
| `adl-core.pif` | `e8188bf0336ab191f1f6cdbe670aa471be55630760fd13d6625a928613b295dd` |
| `adl-nat.pif` | `f7cdf84c6aade7723e66d017d7ed32efb7fd0481619b02d8a030aad8f8be8520` |
| `adl-int.pif` | `683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac` |
| `adl-int-additive.pif` | `2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee` |
| `adl-int-multiplicative.pif` | `0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0` |
| `adl-order.pif` | `1e9dd8c75c5e600eb70fe29dbf9f22dcbf0444efee56db1c0feec2073abfd180` |

These digests identify the reviewed candidate prefix; the publication branch must first verify
the same bytes and digest order on current `main`. The reviewed private candidate for
`adl-core-support.pif` is 595 lines and 12,385 bytes, SHA-256
`47b5c487be3b71ab26ac8a02cebb008533b5dc5962f080900fa72e2bf4a7e436`. This is provenance for
the local candidate, not evidence that this file exists on `main` or is accepted there. Any
different bytes, imports, predecessor digest, or profile requires renewed review of the exact
candidate.

## 3. Staged implementation and review record

Keep each stage attributable in commits and test records. These are review/content boundaries,
not separate `main`-landing prerequisites. Private helper preparation can be completed over B7
after the three VER33i prerequisites have been approved.

### A. Six private member preparations

Prepare the six helpers in adopted order: `Option.isSome`, `Bool.beq`, `foldRange`,
`Option.beqBy`, `Result.beqBy`, and `Prod.beqBy`. Reuse the reviewed member bodies from
`core_support_builders6`; do not duplicate helper definitions or alter the single-member ABIs.
The reviewed private producer sources are `13de5364af1f7b5470cc9804b8cb1f4081a90958`,
`59d5346e0765246101c93ebef1f1fe009ebd9d17`, `4a626419dc5a16db161af0f4f2cb29d990e014b4`,
`f00fa83e58f6737ea221a894778c417a049de917`, `6ed5849e1b07dec5153e8cb895d6009c984b4f67`,
and `546acea71f1eb899bcb94eded52c8a8d746ea372`, respectively; the Prod lesson is
`8599fc5c831a5ae46ad1a00e25e4bf9378ae5d97`. Treat those as source provenance, not as
additional prerequisites or a mandate to merge their branches.
Keep the preparation surface test-only until the combined public API is implemented. Record each
private B7 output digest and raw declaration identity before and after factoring so unchanged
member outputs are demonstrated. Retain each member's independent full-type and raw-binder
checks, grounds, forged-equation refusal, empty footprint, and reviewed-file checks. A member's
preparation commit is not complete acceptance of the six-member implementation until all six
are present and their required checks pass. Bounded commits may split bodies, types, wire checks,
ground cases, or mutants; do not require six large feature PRs.

### B. One public prefix generator

Add only `generate_core_support(prefix: &[&[u8]]) -> Result<String, LayerInputError>` as the
public generator. Reuse the ordinary writer and SHA-256 path. Validate prefix shape before any
writer or hashing work, in this precedence: zero files gives the existing missing-prefix
error; more than 64 gives the existing import-limit error; otherwise the first empty file gives
the existing empty-prefix error with its index; otherwise a count other than seven gives
`WrongCoreSupportPrefixLength { count, expected: 7 }`. Preserve all existing APIs and the
count-first behavior of existing generators.

Exercise nonempty six- and eight-file inputs, empty inputs at lengths six and eight, over-limit
input even when an entry is empty, every empty position in a seven-file list, and seven opaque
nonempty buffers. The opaque case establishes only that output imports bind the supplied bytes;
it does not establish B7 membership or authorize a base. A reordered real B7 list must produce a
candidate whose ordered-import check fails with the exact reader import-mismatch diagnostic.
No partial helper file is returned for any refusal.

### C. Complete candidate acceptance

Run the acceptance below against one complete B8 candidate after the exact B7 prefix. Do not
accept individual helper outputs as a substitute for the combined file.

1. **Inventory and types.** Check the exact 21 names, declaration order, and kinds from
   VER33 §5.2 / VER33i; require no goals and empty transitive axiom footprints for all 21.
   Independently construct all 21 literal full types in a separate `ProofSide` file importing
   exactly B7 plus the candidate. Compare actual canonical binding CTE type bytes before
   normalization and before reading expected aliases. Also check the full structured names and
   kind inventory. Inspect raw wire binder metadata, explicit type arguments, and argument order
   for each telescope, callback, constructor, recursor motive, and minor premise. Check native
   `Option`, `Pif.Result`, and `Prod` constructor binder records in B7 separately; kernel
   interning is not a substitute for wire metadata.
2. **Portable ground corpus.** Retain all 44 reviewed vectors, grouped by member as
   `3/8/3/8/18/4`. Record the actual inputs, callback results, and outputs, not only hashes.
   Preserve the fold accumulator/index-order discriminator, asymmetric and non-reflexive
   callbacks, constructor orders, and distinct universe assignments.
3. **Six well-formed forged equations.** Mutate only the complete candidate's target theorem
   RHS for each of `isSome_none`, `beq_true_left`, `foldRange_succ` (replace by the earlier
   same-typed folded accumulator), `Option.beqBy_none_none`, `Result.beqBy_ok_err`, and
   `Prod.beqBy_mk_mk`. Independently prove each changed proposition is well-formed with the
   correct eight-file context. Keep imports, all other declarations, and the original target
   proof unchanged. Read each full mutant from fresh B7 and require the exact kernel
   `TypeMismatch`, not parse, import, or ill-formed-proposition failure.
4. **Bytes and reader/printer.** Require deterministic regeneration, byte equality between API,
   CLI, and the committed fixture, and the ordinary reviewed-file check/reader-printer
   roundtrip. Verify all seven B7 hashes remain unchanged. Use the ordinary PIF reader and
   printer limits; this plan claims no larger resource bound.

Retain member-level forged controls as well as the six complete-candidate mutants. Definitions
and constructor equations do not imply comparator reflection or algebraic laws.

### D. Atomic fixture, CLI, and Go route

Add the complete fixture and its consumer route together, after the API and complete B8
acceptance pass. The CLI mode is `--core-support` with exactly seven paths in B7 order. Each
input is a regular file read with the existing 64 MiB per-file limit, including the read-time
`limit + 1` check. Do not add aggregate input or generated-output limits. API, CLI, and fixture
must produce identical bytes.

Run the real binary in private child working directories. With zero, six, or eight operands,
require usage status 2 and empty stdout before file access, including when a valid PIF file named
`--core-support` exists in that directory. Preserve explicit `./--flag` legacy file paths and
unknown future bare filenames. Once this mode exists, update the relevant future-mode positive
control so it tests an unreserved filename rather than treating `--core-support` as a generic
path. Exercise input-size boundaries without implying a total-chain or output cap.

Add the exact fixture path `code/specs/data/pif/adl-core-support.pif` as an input to
`rust/adl-prelude`. Go tests must prove the exact eight-file route, language filtering, required
consumer missing-package behavior, fallback/hash inputs, Kiln behavior, and lookalike
non-matches. Keep the route literal; do not use a broad prefix or glob.

## 4. Publication gate and retained limits

The eventual source PR contains the complete candidate, implementation, tests, fixture, CLI,
and route without a partial stable B8 file. Before landing, rerun the owning acceptance suites
on the exact PR head against the landed B7 digests, review the full source delta and fixture
bytes, and obtain independent technical and security review of that exact head. Protected CI
must pass on the same head before merge. If the head changes, repeat affected checks and reviews.
After merge, verify the merged tree, fixture SHA/length, and exact B7 byte mapping; do not infer
publication merely from an earlier candidate or a merge queue state.

This plan does not add reflection helpers, laws, pins, Claims, keys, signatures, admission,
G4, source equivalence, or completion of ADL-004a/ADL-003a. It does not change VER32 wire
semantics, role policy, or signed bases. Any later signed model must bind the full ordered prefix
and its own authorized goals under VER32.
