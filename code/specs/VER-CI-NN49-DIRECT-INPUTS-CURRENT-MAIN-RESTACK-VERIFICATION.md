# NN49 direct-input selector current-main restack verification

## Scope and review state

**Warehouse-only. The selector/test/receipt tree has independent pre-merge
review PASS at `9515180b`, and actual fresh-main merge `b491d26c` has
independent lineage/tree review PASS. Final merged receipt review PASS at
`128ab610`; CI-S19, remote and queue preflight remain pending.**
The branch starts at `main@f7627c1b1991a61c8008d55159dbaf6bf846ed7a`.
Priority `e7fcb3dd`, lineage specification `70919954` and separately reviewed
VER row relocation `46d2024a` precede the selector source. The row relocation
moves identical text to an unused anchor after a preliminary merge-tree found
a collision with queued corpus. Its exact relocated source simulation
`c9cc162d` has tree `94cf6316`. The reviewer found clean merge-trees with all
seven checked queued heads, including corpus and optional Java/Kotlin/Dart
selector; their combined registry blob `0f700568` retains both direct-input
fixes and the other gate entries.

The only production change is `ci-gates.json` blob `f062baca`, byte-identical
to the independently reviewed old implementation `e8fd4c44`: remove NN49's
16-entry broad `packages` clause and preserve every `paths` entry and other
gate byte. `neural_framework_test.go` blob `4f4ec341` is likewise old reviewed
source. The old `cigates_test.go` regression is transplanted, then the one
additional test delta in blob `f2aa85aa` checks Rust Graph source and BUILD
negatives with an affected `rust/bounded-json` prerequisite and proves the
historical clause would reselect NN49 through the same production evaluator.
Graph, workflows, BUILD resolver, and other selector definitions are unchanged.

## Executed local evidence

- Focused NN49 production-evaluator tests pass on Go 1.26.1 (log SHA-256
  `cde847ac`). Full complete-tree `go test ./...` passes all 21 build-tool
  packages (`5e1cddb0`); `go vet ./...` passes with an empty log. The
  complete tree used task-local PowerShell 7.4.7 archive SHA-256
  `cfd57927` for tests that invoke it. The initial sparse broad test was
  invalid for repository-wide inference because omitted unrelated BUILD roots
  appeared missing; the complete-tree run supersedes it.
- On complete exact source simulation `c9cc162d`, normal Git-diff synthetic
  plan controls discover 6,539 packages, pass orphan checks and use no hash
  cache fallback. Rust Graph source plus BUILD changes select 1 changed/992
  affected and 10/33 special jobs, with NN49 **false** (log/JSON SHA-256
  `87503429`/`ab64e9e2`). C++ Graph header plus BUILD changes select 1/2
  affected and 0/33 special jobs (`74aaaa3a`/`c8d58d63`); NN49 is false while
  the `c/iso-harness` BUILD prerequisite remains affected.
- Direct Python neural source selects NN49 alone among 33 special jobs with
  1 changed/10 affected (`f333ad1b`/`3d04444c`). Python matrix source does
  the same with 1/20 (`879206ab`/`aacad333`), C iso-harness direct source
  with 1/352 (`66d27a8c`/`fad0fe3d`), and a valid fixture whitespace change
  with zero package files/zero affected (`6e98a827`/`d9c06f3a`). The
  synthetic commits differ from the fixed selector source only in their named
  direct or graph control paths. Selection does not establish job execution.
- The relocated source simulation's registry-self plan against main f762
  validates 6,539 packages, 1 changed/78 affected, orphan OK and all 33
  special jobs true (log/JSON `5b6d5c2f`/`c53070f7`). A separate disposable
  integration of the preliminary receipt, fresh main8de and P0 corpus fix
  (sim `3685e49b`, tree `2a0a64cc`) yields 6,539/1/78 and the same 33/33
  selections (log/JSON `cb518d8d`/`c53070f7`). Both are normal Git-diff
  plans, without hash-cache fallback. The first shallow-clone fallback plan
  was invalid and supplies no evidence.
- Compiled global document-shard `--check` passes with an empty log. CI-S20
  reports no new violations among 670 shard directories (`ac235026`), with
  inherited stale-baseline warnings. Actual build-tool boundary sync passes
  (`7f18a34b`). The exact-stack human-language corpus test fails 3/4 on the
  inherited `engram-docs` comment-only mention (`b709336c`). A disposable
  source+reviewed P0 fix merge `bcdef90d`, tree `330111a5`, preserves selector
  blob `f062baca` and detector blob `cc10f62d`; its corpus suite passes 6/6
  (`2b4decfb`). This is integration simulation, not an exact-stack corpus
  pass or merged fix.

Fresh `main@8de2f78a` has 22 incoming Rust chief-of-staff paths and no
intersection with the selector's scoped source or docs paths. The independently
reviewed read-only merge of preliminary receipt sim `d3a118a0` with main8de
has tree `ec4d4b3d`, preserves registry/test blobs and diff-check cleanliness;
its P0 corpus merge is also clean at tree `2a0a64cc`. A normal feature-only
plan on that read-only main8de merge validates 6,539/1/78, orphan OK, no
fallback and 33/33 special jobs true (log/JSON `c47dc5a4`/`c53070f7`).

The actual merge commit `b491d26c` has parents exact reviewed feature
`b17565db` and `main@8de2f78a`, and tree `98fd1a47` equals its independently
reviewed merge-tree. Its source/test registry blobs remain `f062baca`,
`f2aa85aa` and `4f4ec341`. On that exact merged tree, focused production
evaluator tests pass (`494a492a`), `go vet ./...` passes empty, compiled global
shards pass empty, CI-S20 reports no new violations among 670 directories
(`ac235026`), and actual boundary sync passes (`7f18a34b`). The 21-package
full Go suite above is source-bound evidence because the incoming main changes
only Rust chief-of-staff files; it was not rerun in full after the merge. The
normal exact merged-head plan against main8de validates 6,539/1/78, orphan
OK, no fallback, and all 33 special gates true (log/JSON `3b79d2dd`/
`c53070f7`). The actual head merge-trees cleanly with queued P0 corpus fix
(tree `8ecceb06`). Its corpus 6/6 result above is source-bound simulation,
not an exact-stack pass.
The Rust Graph cycle branch may be sequenced after this selector to avoid
redundant NN49 CI; this correction addresses CI selection cost rather than
Graph behavior. The queue request for this branch must wait after
`warehouse/corpus-comment-only-main` because the inherited exact-stack corpus
failure is a release prerequisite.

No native six-language NN49 conformance job, native Windows execution, hosted
CI, PR, merge, publication or SAT proof is claimed by these local checks.
