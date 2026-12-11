# Register the Ingot-4 specs as products repository inputs

`code/sites/products/data/nibble-4.product` now names
`code/specs/PF46-ingot-4-cpu.md` and `code/specs/ING00-ingot-cpu-family.md`
(the Nibble-4 → Ingot-4 rename, #21025), but `productsDocsPaths` did not list
them, so `TestProductsDataPathsAreRepositoryInputs` failed on main and an edit
to either spec would not have rebuilt the products site. Both are now listed.
