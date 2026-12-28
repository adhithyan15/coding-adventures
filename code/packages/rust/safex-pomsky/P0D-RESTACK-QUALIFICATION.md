# Fixed-width choices on the merged ASCII-set parent

Source checkpoint `dcb6bff2243a0a8451cf48472fc779419c06ac3b`, tree
`2d88e222eb0b0384bdc3f5d6b801ba87f66abfbf`, preserves the qualified P0d
source, tests, fixtures, grammars, both BUILD recipes and package manifest from
`8c17666acd25204e95f3c123766fe4b244acd759`. This integration adds no matching
profile, authority, dependency grant or budget exception.

## Actual parent and preserved behavior

PR #24078 merged exact head `9f8f4e52bc957ed596728bba6dd6ed01d444a968` as
squash `49452843fc8c8169a2e113ba7f290eceabc762c8`. The child incorporated
that final head first. Independent review verified the squash equals its first
parent plus that head, and that it is an ancestor of pinned main
`9857662fe4b713f91722b895ace96b5605c09168`. The ancestry bridge followed
those checks and parent incorporation; the normal main merge came last.

The original feature boundary is the actual two-parent integration
`39f1b76bfda9a94e257852b9183d40bb9d7d67b6`, with parents qualified P0c
`5621a6ba9f124fba47bc88ed97d2c09702489691` and main
`e0054da88956eb5b387598ad11d55a3140148d0b`. Its historical conflict
resolution is preserved, not described as a conflict-free automatic merge.
Before/after complete own patch payloads are byte-identical after removing full
Git index/hunk metadata, SHA256
`6866cf19a84f2733c992ed50ecd8a2a83dcbb48fa8373e791f22f93c242d5c78`.
Raw patches differ in metadata, including one README hunk-context label.

Four documentation conflicts retained the opt-in choice contracts. Three final
parent paths were byte-identical to the earlier P0c parent; the package README
also retains its new two-line parent-qualification link. All fourteen recursive
local package source trees/manifests remain identical, as do all 156 previously
retained evidence leaves. Parent evidence additions are kept separately.

Explicit groups, positive equal UTF-8 **byte** widths, original spans, decoded
CR-data refusal, aggregate source/branch/node/work/storage bounds and checked
VM admission remain unchanged. Legacy profiles and their refusals remain
unchanged. Structural IR still survives; there is no frontend flattening,
fallback, external process authority or claim of equal Usage across different IR.

## Fresh checks and evidence availability

Complete `bash -e BUILD` passes **57 tests/doctests** on this checkpoint. This
includes the original literal/class suites, owned malformed-stage/storage and
global-budget controls, choice grammar/model tests, and all 33 retained positive
reference patterns / 15,000 cells. The two unequal-byte controls retain zero
matching queries and typed frontend refusals. No new external oracle run occurs.

Scoped fmt, all-target Clippy with warnings denied and shipping-library checks
pass. Cargo policy verifies 71 approved names across 1,898 manifests, preserving
the existing language-only dev dependency exception. CI-S17 retains seven
exceptions. The valid package monkey-patch scan finds zero findings in 22 files;
an initial invocation correctly refused a separate inert grammar prefix with
no scannable source. That refusal is not a grammar-policy pass or a waiver.
Independent grammar regeneration remains covered by BUILD.

Direct capability analysis passes thirteen files / 137,179 bytes, with four
explicit G-1 dependency-analysis gaps. They remain unresolved analysis scope,
not a whole-graph certificate. No grant list changed. The inherited workspace
change adds the Rosie member/lock record; existing lock entries, profile tables
and tracked Cargo configurations remain unchanged. Windows BUILD is unchanged
and was not locally executed.

Checks use one Cargo job, no incremental compilation or debug information, and
the recipe's package test optimization level 2 with debug assertions and
overflow checks. Supervisor elapsed times are not performance measurements.

Historical isolated source coverage remains [the original P0d record](FIXED-WIDTH-CHOICE-QUALIFICATION.md#functional-and-source-line-results):
choices has LLVM file lines 786/809 (97.16%) and distinct annotated rows 768/782.
Its owned test hooks are included; it is not branch or pure-production coverage.
Twelve original native/profile/export files were rehashed unchanged, including
the earlier diagnostic. Coverage was not rerun or relabeled by this integration.

The public [summary](evidence/p0d-restack/SUMMARY.json) contains repository
identities, finite counts and limits. Fresh raw command logs, operational
transport/branch receipts, private checkout paths and local archives remain
local and are not part of this public artifact. Previously public reference
and coverage records remain unchanged. This is not a complete archival paper
artifact, loader attestation, broad compatibility claim or speed result.
Independent final-tree review and the fresh delivery gate remain required for PR.
