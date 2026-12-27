# Standalone language qualification

The readable front end is based on the landed regex component, whose final
head is `108ad237aa6e9fe298b3fd34c43681b61ef27a9d` and squash on main is
`363903aff18054c15b15ad3975d2c691165224ea`. The squash's complete tree equals
the contained parent head; recording its ancestry changes no compiled input.

## Completed technical checks

- The complete package BUILD passes after host parameter admission was added.
  Its configured optimization, debug assertions and overflow checks stay on.
- The boundary tests pass after a test-initializer style adjustment. All-target
  Clippy with warnings denied, package formatting and the non-test library
  check pass. No production source changed in the style adjustment.
- The structural dependency-policy check verifies the single narrowly scoped
  `regex-syntax` exception and matches 71 names across 1,887 manifests. This
  mechanical result does not supply the explicit owner approval described below.
- Independent source review covers parsing/checking/lowering/Unicode,
  compiler/linking/loader bounds, splitting/diagnostics and repository
  integration. The parameter-input finding was corrected and passed re-review.

The corrected compiler blob is `9ea7f78d0ddb9092901bef1c3b61350860b886bc`;
diagnostics are `c6ac91819124bd0f125b1ea2b81be2e7992cd505`, and explanation
is `1da5db8407a69238a3b83e121fb00fac4a7f03ca`. All public adapters admit
parameter map shape, and values are checked before linking, cloning, lowering
or report construction. Known value errors retain their declaration spans.
Template and root-source admission have separate ordinary boundary coverage.

## Explicit dependency review before release

B06 requires the repository owner's explicit review when adding a test-only
exception. The prepared entry grants `regex-syntax` only in
`code/packages/rust/safex-lang/Cargo.toml` under `dev-dependencies`. Independent
Unicode table, lexical-codepoint and grammar-structure checks use it. The crate
adds no third-party runtime dependency. The owner explicitly approved this exact test-only exception in the Codex
conversation on 2026-12-27: “Approve this test-only exception.” The approval is
recorded in [PR #22667](https://github.com/adhithyan15/coding-adventures/pull/22667)
and in the registry metadata. It grants no runtime use or other manifests.
The policy checker/workflow remain unchanged.

## Scope

The injected module interface constructs no host-backed loader. The directory
loader is not part of this release. The full default BUILD runs its bounded
campaigns; ignored longer campaigns remain ignored. Windows qualification is
left to PR CI rather than claimed from this Linux host.

## Approval and current-main checkpoint

The slice incorporates main `2ccd41c7e61b08c8105159eb203890c3d57c5c15`.
The intervening upstream changes affect Python packages/specs and lessons;
the Rust and grammar subtrees are unchanged from the qualified parent. The
child's complete patch is identical before and after the main merge. The final
approval change updates only registry metadata and qualification documentation;
all reviewed Rust source and grammar files are preserved. Existing complete
BUILD and boundary/lint evidence remains applicable. The post-approval policy
check verifies the scoped exception and 71 names across 1,887 manifests; all
four documentation tests pass after the prose update. Final technical review
binds the release tree before its Ready record is added.

## Capability-analysis follow-up (current correction)

A separate dependency scan after opening the PR found unanalysable diagnostic
macro attribute/path splices, a pure module declaration named `print` classified
as stdout, and an inclusion boolean classified as a forwarded include macro.
The PR was returned to draft with auto-merge disabled before landing.

The correction preserves all 59 diagnostic identifiers, their order, ALL slice
and stable string mappings as literal declarations. The pure implementation is
named `formatting` with an explicit public `print` re-export, preserving caller
paths. A descriptive local inclusion binding avoids the macro-forwarding
ambiguity without changing the AST or printed text. Both BUILD files now run
capability analysis first. No stdout grant, scanner exemption, dependency
scope change or native loader is added. The package scan passes on 20 files;
it still reports its documented five direct dependencies as not automatically
analyzed. Existing manual source/interface reviews cover those boundaries;
this result is not a transitive-analysis certificate.

Earlier complete checks above describe the baseline source. The correction
changes diagnostics, formatter organization and BUILD qualification, so a new
complete BUILD, formatting, all-target Clippy and non-test library check are
required before review and the batched release push. No Ready claim is made
for this in-progress source.
