# Register the VM page and language page specs as products repository inputs

The new `lang-vm`, `semantic-ir`, `paint-vm`, `neural` and `wasm-runtime` product
records name specs (LANG02 to LANG05, LANG83, SIR10, SIR25, P2D00 to P2D10, NN00
to NN49, W01, W05, 07c), one blog post and one fixture that `productsDocsPaths`
did not list. The language pages already on the branch they were merged with
(Brainfuck, Dartmouth BASIC, McCarthy Lisp, ALGOL 60) name further specs that
were also missing. `TestProductsDataPathsAreRepositoryInputs` failed until all of
them were added, so each is now listed in sorted order.
