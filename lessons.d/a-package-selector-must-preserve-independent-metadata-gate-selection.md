---
category: CI & GitHub Actions
---

# A package selector must preserve independent metadata gate selection

The first KILN10 selector test expected every action-key package path to select
only `kiln-sandbox`. Source and module changes did, but `BUILD_windows` also
correctly selected `build-windows-recipes`, and `required_capabilities.json`
also selected `contracts-capability-cage`. The test rejected existing shared
metadata checks even though the new package routing was correct.

Keep the dedicated gate assertion and explicitly preserve the expected shared
gate for each metadata input. Test source-path selectivity separately from
cross-cutting metadata rules, and include sibling package and other-language
controls. Do not weaken production gates to satisfy an overly narrow expected
set.
