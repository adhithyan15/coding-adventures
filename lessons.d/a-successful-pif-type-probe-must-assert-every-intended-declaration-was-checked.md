---
category: Testing & coverage
---

# A successful PIF type probe must assert every intended declaration was checked

An independent proof-side type probe covered the four generated arithmetic
definitions and twelve equations, but its expected-type builder accidentally
listed only two definition signatures. The proof file still type-checked, so a
successful reader result did not prove that every intended type was compared.

Pin both the literal expected declaration names/count and the actual parsed
check-file inventory. Then an omitted expected type cannot silently turn a
complete-coverage claim into a valid check of only a subset.
