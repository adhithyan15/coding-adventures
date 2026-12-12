---
category: Testing & coverage
---

# Build deep lifecycle fixtures from named leaf records

Adding one more native/source/MIR/inventory layer to a large inline fake report
left a dictionary brace unclosed. The test failed to parse before exercising
any behavior. Construct the native result and named build/inventory/MIR/source
leaf records separately, then assemble the outer fixture. This makes ownership
and identity links reviewable and avoids counting braces in a compressed tree.
Run focused parsing/lint/tests before broader validation.
