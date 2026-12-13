---
category: Testing & coverage
---

# CLI argument regressions must decode byte-valued context fixtures before parser assertions

The first new selector unit invocation passed the byte-valued `_context()` fixture directly in an argparse argv list. Argparse raised a TypeError while iterating byte integers, before it could observe the missing selector feature. That setup failure is not product RED evidence. Decode the canonical UTF-8 fixture into one string token and retain the corrected run: the old parser then rejects the new flags as expected. Inspect the intended observer and exception before crediting a failing regression. The separately captured old installed-wheel unknown-option regression already used string tokens and remains valid.

The first broad source-suite command also omitted the existing controller's
`NN59_LOCAL_SOURCE_REVISION` input, so its two local integrations correctly
refused setup. Supply the exact private HEAD explicitly, retain that setup
diagnostic, and rerun the affected suite. Do not credit it as product RED.

For new graph semantic controls, rebind the config's graph digest before
expecting graph-parser diagnostics: otherwise the earlier config crosslink
correctly refuses first. The first added controls exposed that observer-order
assumption and two guessed diagnostic spellings. Keep the diagnostic run, name
the actual numeric/UTF-8 parser reasons and rerun only the corrected controls.
