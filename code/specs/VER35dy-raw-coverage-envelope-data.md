# VER35dy — Bounded raw LLVM coverage-envelope data

Work item #22005 under #21303/#21161/#21158 follows section inventory #21405
and passive ELF prerequisite #21993. This local feature composes those reviewed
unpublished prerequisites explicitly. Existing PR babysitting and publication
priority stay first. Commit this contract before production code.

## Original-byte entry and fixed classic profile

Add `ver35_coverage_envelopes.decode_coverage_envelopes(payload)`, taking only
original immutable ELF bytes. Re-admit them through unchanged VER35dx and its
Linux/x86_64 ELF64/little-endian loader profile and8MiB file/2MiB selected-byte
bounds. No caller architecture, version, parser, backend, path or limit option.
Do not accept caller-constructed section DTOs instead of original bytes.

Require exactly the three classic selected roles `__llvm_covmap`,
`__llvm_covfun`, `__llvm_prf_names`, all nonempty. Presence of any other selected
known coverage family refuses even when empty; unknown coverage namespaces
already refuse in VER35dx. Other opaque ELF headers remain retained there.
Covmap/covfun require declared alignment8 and file offsets aligned to8.
Profile names require alignment1 and at most64KiB; retain their bytes opaque.
This is a narrow framing profile, not support for every LLVM producer/target.

Pinned public LLVM revision0a5579eb649d3634a9c30ac873300cc2944fa070 defines
INSTR_PROF_COVMAP_VERSION6, named CovMapVersion::Version7. This raw version is
independent of JSON3.1.0. CoverageMapping.h/InstrProfData.inc define16-byte
module headers and packed CovMapFunctionRecordV3 headers with inline payloads.
The source reference defines layout; it authenticates no inspected compiler.

## Module envelopes

Read each16-byte `<IIII` header as original NRecords, FilenamesSize,
CoverageSize and Version. Require NRecords0, CoverageSize0 and Version6 in
every unit; dedicated function records are separate, so zero NRecords is not
a zero-function claim. Require1..64KiB filename payload bytes fitting the
original section. At most64 units and512KiB aggregate filename bytes.
Retain every unit in original order, all header fields/bytes, section-relative
and absolute file offsets, exact opaque filename bytes and present padding.
Do not decompress, normalize filenames, compute name references or deduplicate.

## Function-record envelopes

Read each packed28-byte `<QIQQ` header: opaque64-bit NameRef bits, uint32
DataSize, opaque64-bit FuncHash and opaque64-bit FilenamesRef. Preserve all
bits without treating the integers as authenticated/resolved function names.
DataSize may be0..64KiB; its declared body must fit the original section.
At most4096 records and1MiB aggregate body bytes. Zero-length bodies stay
explicit opaque records, not evidence of zero effects or a valid region body.
Retain each original header/body/offset and present padding in original order,
including duplicate references. Reference resolution, semantic identity,
counter/region decoding and any duplicate interpretation are separate work.

## Alignment, complete framing and allocation order

Every unit/record starts on an8-byte section-relative boundary. After its
body, advance to the next8-byte boundary. Every present intervening padding
byte must be zero and retained. A final body may end exactly at section end
without trailing padding; a final partial/full alignment gap of zero bytes is
also retained explicitly. Never require bytes beyond section end or silently
discard arbitrary tail bytes. Extra bytes beyond a completed alignment gap
must begin another complete header; otherwise refuse truncation.

Plan all units and records first: check header availability, count, reserved/
version/size/range/aggregate fields and padding before creating filename or
function body slices. Fixed-size header reads and at-most7-byte padding checks
do not allocate from untrusted sizes. Only after both plans and the profile
name bound pass, create frozen retained envelope records. Keep the lower
section/file bounds unchanged. Combined maximum body/name/header/padding/name
role sizes fit the existing2MiB selected-byte cap; individual cap+1 controls
must reach their intended guard rather than an earlier unrelated failure.

## Immutable result, controls and remaining obligations

Return frozen original section inventory, module-envelope tuple, raw function-
envelope tuple and profile-name bytes. A fresh JSON-ready description reports
original ELF/section/envelope identities, offsets, declared fields and raw
record counts with fixed framing/data-only scope. Distinguish stored raw
records from resolved functions. Render opaque64-bit reference/hash bits as
fixed16-character lowercase hexadecimal strings in descriptions; model fields
retain unsigned integers and original header bytes. JSON number consumers must
not silently round those opaque identifiers. No plaintext filename/function interpretation
or caller-provided authenticity/eligibility field is admitted. Errors use
fixed text without input bytes, names, reference values, hashes or paths.

Use complete independent synthetic ELF/section/envelope fixtures, never
executed. Preserve old profiles. Test mixed/unknown versions and families,
required/empty roles, alignment, each truncation/padding/reserved/range failure,
zero-body and duplicate-reference retention, immutable models, closed API and
real64-unit/4096-record/64KiB per-blob/512KiB filename/1MiB body/64KiB profile-name
limits and+1, including a complete combined-max positive. Test all planning
refusals with direct fixed diagnostics and independently invalid later
premises, not runtime replacement or lowered global constants (CI-S16).
Run meaningful focused coverage, full related local-stack tests, registry,
Ruff/docs/lessons and independent exact-head review before preservation/push.

Retained actual artifacts may be inspected later only as bounded data with
detailed evidence private. This establishes framing of section-declared raw
envelopes only. Filename/profile-name decompression, references, counter/region
semantics, source byte/character spans, complete mapping/function/instruction
universes, virtual mapping, native/production/source binding, SDK/compiler
origin and complete effects remain unestablished. Capability/eligibility stay
unevaluated. No native tool/parser/candidate execution, executor/store/adoption,
registry/key/account/enrollment/F13 or package qualification operation.


## Standalone main delivery of the original-byte envelope profile

This delivery begins at actual main6f472cdeab679aec8419f5260c0d9c07dc83c093.
Passive ELF#22015 and section inventory#22047 have actually merged with native
required gates, as have the separate JSON/LCOV data prerequisites. The complete
production/test fixture AST closure was resolved before copying; all four local
prerequisite blobs exactly match reviewed
 dcf500779e7a093057216b7b5793dd406bd4de10 and this main tree.

Preserve all five non-spec files byte-for-byte from that reviewed shelf and
its entire normative spec prefix, including the portable opaque-reference
clarification. Commit this delivery appendix first, then copy original test
and registry before implementation. No later filename/profile/reference/region/
strict-graph shelves enter this thin slice. Source/ELF/header/name/body/padding
limits and diagnostic unknowns remain unchanged. Preserve all current main
source/config/schema/CI/build/policy behavior, including the unrelated upstream
Rust game-asset-pack change; no native Rust qualification is exercised here.

Run a fresh bounded pure-data suite and focused meaningful coverage, all registry/
runner contracts and structural entry validation while executing only this new
registered command. Exclude candidate/artifact-entry/release-floor execution.
Run scoped policy/Ruff/docs/lessons/whitespace, exact copied blob/mode/prefix and
whole prerequisite-closure proofs. Independent exact-final-head review precedes
normal push, attached PR and protected squash auto-merge. Verify actual merge
twice at expected head plus both named native CI gates; archive/fetch/prove
final AND original shelf reachability before clean OWNED checkout cleanup.
The original copied shelf is not thereby an ancestor; preserve both histories.
Max two own PRs; active failures/conflicts/actual merges interrupt local work.

Opaque framing does not decode filenames, profile names, references, counters,
regions or an independent semantic function universe. Existing strict graph
refusals and #21303 unknowns are unchanged. It does not authenticate source/
compiler/tool/evidence origin, prove effects or grant capability/release eligibility.
No actual nativeSDK/candidate/LLVM/container/private actual evidence, registry/
publication/key/account/enrollment/signing/F13 or qualification operation.

Fresh delivery observations:244related pure-data tests across26modules pass
with zero skips, excluding candidate/artifact-entry/release-floor execution.
The11focus groups pass with110/110statements and34/34branches covered.27registry/
metadata contract tests pass;38entries validate structurally and only this new
eleven-test registered command was executed. Two scoped Python paths have zero
policy findings; Ruff/docs/3002lessons/whitespace pass. All five non-spec blobs
and canonical Git modes match the original shelf; the whole normative prefix
and four production/test-fixture prerequisites remain exact. Upstream Rust,
shared schemas, Go/build/CI and allowance bytes remain unchanged. These are
bounded development/data checks, not authenticated native or release evidence.
