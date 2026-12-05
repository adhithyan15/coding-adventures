---
category: TypeScript / JavaScript
---

# A fixed-width type is ir.core; only fixed-width IR constructs add ir.fixed

When checking Warrant R9 `requires`, distinguish type features from IR operation tags. `U8` and `U16` are core types; they do not add `ir.fixed` by themselves. That level is reached by constructs such as `bit_xor`, `checked_add` or `widen`. For example, an op returning `U16` whose changed fault expression is a `match` on `Bool` reaches `ir.tuple` and `ir.data`, plus core, but not `ir.fixed`.

This mattered when a test changed `xor-lsb` from its real `bit_xor` template to a synthetic Bool match and kept `ir.fixed` in the declared requirements. The source reader correctly rejected the stale declaration. Derive reach from the actual expression tags and `typeLevels` rules for the complete target signature; do not infer a feature from a type name or retain requirements from the replaced template. Keep this structural-reader test separate from exact generator/oracle attestation of canonical fault templates.
