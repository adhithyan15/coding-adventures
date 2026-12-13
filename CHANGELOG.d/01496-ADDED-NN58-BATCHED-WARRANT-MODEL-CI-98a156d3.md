### Added NN58 exact model admission and batched CI

- Preserve the existing NN57 required gate/output/roll-up while batching Torch
  and NN58 model validators with the NN58 admission tests under one compiler
  build. Select all consumed helper/test/model/spec and compiler inputs.
- Pin twelve NN58 identities/kinds, seed58/128 and two named arithmetic model
  mutants. This is bounded integer model admission, not Python source proof.
