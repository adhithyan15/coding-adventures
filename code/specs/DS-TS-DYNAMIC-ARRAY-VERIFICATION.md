# TypeScript dynamic-array verification

## Source and scope

This restack starts from reviewed optional-port selector fix `warehouse/optional-build-tool-gates-main@672ebd9760e71a243b7311ac0d14b1dbbf498623`, itself on exact main `6921e6017f0286f4c586b0ccbb96105e22ff87c2`. Main has no standalone `@coding-adventures/dynamic-array` package or TypeScript dynamic-array profile. The contract is the spec-first `DT00-typescript-dynamic-array.md` change. Package source, tests and metadata match the reviewed feature commit `55c18cbc830f2ef4655af8c49287e9f0f0700922` after its spec parent `8b96fb0cd4a8d814104c003cb2ffb708be31ad8c`. Its old tip `f3b948d1` was not transplanted: shared build-tool boundary projections and fixtures were regenerated from current main.

The package provides checked `get`, `set`, `append`, `pop`, `insert`, `remove`, `clear`, `length`, `len()`, `capacity`, `toArray`, and snapshot iteration. Invalid indexes and capacities throw `RangeError`; failed growth leaves the array unchanged. It adds no changes to existing collection APIs and has no local package dependents yet.

## Package and consumer gates

Node 24.22.3 `bash BUILD` passed all 13 tests with 98.43% line, 98.04% branch and 100% function coverage. The package tests include an independent native-array model over all 16,105 histories through four actions from an 11-action alphabet, 256 seeded histories, a 256-case byte-addressable replay corpus, and a deliberately faulty insert adapter rejected by the model. These are bounded checks, not a proof.

`npm pack` produced `@coding-adventures/dynamic-array@0.1.0` with SHA-256 `aca00d12441fa64cba51f2fc71f063e940135aca052ac1333798aa95624835c7`. An independent strict NodeNext consumer installed that tarball, compiled with `strict: true` and `skipLibCheck: false`, and exercised bounds, insert/remove, and snapshot iteration.

## Shared build-tool boundary

A metadata-complete checkout found the new `code/packages/typescript/dynamic-array` root in `typescript-workspace-configuration`. The canonical boundary digest changes from `e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d` to `a2536662a4757e1dd2dac8cea4f28be04108bb49ae08b58c882d7df2d8d9dc45`. Running current-main `sync-boundary` regenerated the canonical boundary, projections, digest assertions and fixtures across 31 shared paths; `sync-boundary --check` then passed. `validate-corpus` passed 210 cases and 328 files. No language source-input registry change was made.

The Go 1.26.1 test `TestBuildToolPortConformanceSelectorsStayIndependent` passed. A disposable full-tree exact-diff `-emit-plan` simulation exposed that the original registry selected Java/Kotlin/Dart optional conformance through affected-package closure, despite no direct port source changes. The reviewed selector fix removes the optional gates’ package clauses while retaining their direct source paths. Repeating the actual plan against that fix as diff base selects the neutral conformance gate and does not select the Java/Kotlin/Dart optional conformance gates. The selection run disabled unrelated repository-wide orphan-crate validation because main contains a stale `code/BUILD-EXEMPTIONS` entry; the gate verdict itself completed. This is local plan evidence, not hosted CI or a claim that optional ports build this repository.

No SAT/SMT or general proof applies here. No benchmark, registry publication, hosted CI, native Windows run, PR, or merge is claimed. Independent Luna correctness/security review passed at exact staged tree `41b9dbbe8d81573a970ceb553c3dd9cd8f998f27`; this receipt-only status transition received narrow re-review.
