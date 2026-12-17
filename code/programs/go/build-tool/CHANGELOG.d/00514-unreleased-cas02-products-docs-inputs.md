# Register the CAS spec and address vectors as products repository inputs

The new `cas02-object-store` product record names `code/specs/cas.md` and
`code/specs/fixtures/cas-addresses-v1/vectors.json` as evidence.
`TestProductsDataPathsAreRepositoryInputs` requires every spec or fixture a
product record cites to be listed in `productsDocsPaths`, so both are now
listed. A rename or deletion of either file rebuilds the products site, and its
links don't go stale.
