---
category: CI & GitHub Actions
---

# A products record must not cite a path that is already another package's routed repository input

**What went wrong.** PR #21514 (portfolio pass 3) cited `code/specs/BVM12-java-board-vm-protocol-foundation.md` in `board-vm.product` and `code/specs/fixtures/hamurabi-v1/cases.json` in `games-and-emulation.product`. `TestProductsDataPathsAreRepositoryInputs` requires every cited path to be in `productsDocsPaths`, so both were added there. Both paths were already routed repository inputs of other packages (`java/board-vm-protocol` and `rust/hamurabi`). Routing tests build a minimal discovered package set, so the extra `unknown/products` consumer made three of them fail in the CI build shard: `TestBoardVMProtocolCorpusSelectsDeclaredConsumers`, `TestBoardVMJavaAndResetRepositoryInputRoutesCoexist` and `TestHamurabiCorpusSelectsRegisteredRustConsumer` ("repository input consumer unknown/products ... is missing from discovered packages"). Only the single products-paths test had been run locally.

**Fix.** Cite a path no other package consumes: the package directory (`code/packages/java/board-vm-protocol`) or the spec (`GAME01-...md`). Then drop the shared paths from `productsDocsPaths`.

**Do differently.**
- After adding entries to `productsDocsPaths`, run the whole Go build-tool suite (`cd code/programs/go/build-tool && go test ./internal/graphdiff/ .`, about 75 s), not only `-run TestProductsDataPathsAreRepositoryInputs`.
- Before citing a spec or fixture in a record, `grep -rn '<path>' code/programs/go/build-tool/*.go` to see whether it is already another package's input.
