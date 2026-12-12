---
category: Rust
---

# A Warrant parameter named bit shadows the bit model helper

A new VOS contract model used `bit` as a helper parameter name. `warrant-grammar`
reserves that name for its built-in bit-operation helper and rejected the part
with `W0203 ShadowedBinding` before type checking.

Use a domain-specific name such as `slot` or `bit_index` for the parameter.
Run `vos-link gen-contract` immediately after editing contract and lemma parts;
this catches reserved-name conflicts before the evidence table is generated.
