# DB-E169 — Publish Go B+ root and page traversal primitives

Release a checksummed root catalog, a bounded point traversal and an
ordered leaf scan. The selected path can retain its own page images
for a subsequent catalog-aware update.
[Root catalog](DB13c5-go-bplus-root-page.md) · [Point traversal](DB13b1-go-bplus-point-traversal.md) · [Capture](DB13c7b2-go-bplus-capture-path.md) · [Leaf scan](DB13b2-go-bplus-leaf-chain-scan.md)

Carry the root catalog from `bcdeeb60623`, the traversal and scan
packages from `2abe9d20946` and `157d12b5b96` with their admitted v1
manifests from `3dcab851bed`, and the path capture extension from
`65d6d7c2e4c`. Each contract lands before its implementation change.

Check exact root catalog framing and vacancy, left-to-right ordered
reads, selected child routing, cycle and depth refusals, malformed
node precedence and detached capture. Reconcile the actual package
closure against fetched main. Run both lists, race, vet, tidy, guided
inputs, mutation controls and the full metadata suite. Verify selected
native jobs and both required gates before automatic merge, then
compare every reviewed path on fetched main.
