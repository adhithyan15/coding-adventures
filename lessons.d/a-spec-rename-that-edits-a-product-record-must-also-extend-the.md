---
category: BUILD files & dependency management
---

# A spec rename that edits a product record must also extend the products repository-input list

**What went wrong.** PR #21025 renamed Nibble-4 to Ingot-4 and pointed
`code/sites/products/data/nibble-4.product` at two new specs,
`code/specs/PF46-ingot-4-cpu.md` and `code/specs/ING00-ingot-cpu-family.md`.
It did not add them to `productsDocsPaths` in
`code/programs/go/build-tool/products_docs_input.go`. The drift guard
`TestProductsDataPathsAreRepositoryInputs` caught it, but only in the
build-tool's own tests, which a docs-only PR does not select. So the PR merged
green and main's build-tool tests failed for every later PR that touched the
build tool (first seen while merging main into #21014).

**Fix.** Add both specs, in sorted order, to `productsDocsPaths`.

**Do differently.** When a PR edits any `code/sites/products/data/*.product`
or `pages/*.page` file to name a new `code/specs/...` or `code/sites/...` path,
run the guard locally even though the build tool is not in the diff:

```
cd code/programs/go/build-tool && go test . -run TestProductsDataPathsAreRepositoryInputs
```
