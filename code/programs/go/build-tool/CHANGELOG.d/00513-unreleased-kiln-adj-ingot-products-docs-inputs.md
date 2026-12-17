# Register the Kiln, adjudication, Ingot and Warrant specs as products repository inputs

The `kiln`, `adjudication`, `nibble-4` and `warrant` product records now name
eight specs that `productsDocsPaths` did not list: `ADJ-CPU-FIRST`,
`KILN14-native-request-audit`, `KILN15-native-request-caller-assertions`,
`KILN16-package-sdk-distribution-bindings`, `ING04-ingot-4x`,
`ING05-ingot-brick-kit-v1`, `GPU00-ingot-g1` and `VER04y-warrant-machine-refines`.
`TestProductsDataPathsAreRepositoryInputs` failed on `main` once those product
records landed, which failed the `go/programs/build-tool` package in every
pull request that merged `main` and ran the Go build-tool tests. All eight are now
listed next to their siblings, so a rename or deletion rebuilds the products site.
