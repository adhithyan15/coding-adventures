# VER35bu — Distinct LLVM function-sum and file-line metrics

#21303 corrects VER35bs/bt's cross-count assumption before further code. First
actual18-frame detail run correctly refused: LCOV summary959/152lines, but
sorted whole-file DA records944/146. Preserve failed private evidence. Pinned
LLVM0a5579eb649d3634a9c30ac873300cc2944fa070 semantics:

- CoverageReport::prepareSingleFileReport obtains instantiation groups and
  adds FunctionCoverageSummary into FileCoverageSummary; addFunction sums
  LineCoverage across those groups.
- CoverageExporterLcov::renderLineExecutionCounts obtains merged whole-file
  segments through CoverageMapping::getCoverageForFile and iterates their
  unique mapped source lines.

Overlap and file/expansion selection therefore give distinct metrics. Do not
equate either count or hit sum, infer a discrepancy as a proven omission, or
report an unperformed independent reconciliation. Preserve existing
decode_native_lines same-count API/profile and all its refusal behavior.

Add separately named pure `decode_llvm_file_lines(payload, *, source)` using
the same exact bytes/source/record/row/token/sorted-unique/physical-line bounds
and independent normalized summary decoder. Only its cross-count semantics
differs: retain function-group-summed LF/LH independently from unique whole-file
DA counts/hits, with no equality or invented inequality check between different
units. Descriptions explicitly name profile, both line-count bases and
mapping/summary reconciliation not-established. Preserve immutable bytes,
ordered rows and all reported-data-only/unbound/unauthenticated/unevaluated
states; arbitrary consistent producer data still grants no authority. Strict
same-count profile must keep rejecting an overlap example accepted as separate
unqualified metrics by the new entry.

VER35bt's owning application selects only the new fixed LLVM file-line entry.
Keep exact normalized summary bytes equal to the separate owned summary, all
source/ELF/profile/tool/library/runtime/cleanup guards and every fixed command.
Retain the lower-level profiles and report both metric bases explicitly; add
mapping completeness/reconciliation not-established to the measured wrapper.
No source/command/profile override, host native parser, threshold change or
semantic/capability/release qualification. Actual eighteen-frame run must be
repeated after correction; prior failed18frame run never becomes a passed run.

Add overlap/nonoverlap/differing-hit regression tests, unchanged strict-v1
refusals, source/order/token/budget controls shared by both entries, explicit
data-only state/privacy and actual pinned18-frame output. Update the existing
summary and line docs to name function-group aggregate vs unique whole-file
metrics, without rewriting old raw evidence. Independent mapping validation
remains tracked in #21303; after successful bounded diagnostic admission,
inspect actual uncovered file lines before extending meaningful closed native
controls under #21300. Full validation and renewed exact-head independent
review before push. F13 unavailable; no registry/key/account action.
