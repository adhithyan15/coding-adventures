---
category: Testing & coverage
---

# Negative model admission fixtures must parse before refusal is credited

The first NN60 admission fixture put an example expression on its header line.
The compiler correctly rejected that syntax; negative CLI tests then appeared to
pass because the fixture failed before suite admission. Those logs are retained
as invalid qualification evidence, not as a detected runner weakness.

Use canonical multiline Warrant syntax and parse every model fixture with the
real compiler before testing runner exit status. The corrected regression ran
fifteen checks and failed ten against the old runner; the repair passed all
fifteen. Keep parser/setup refusal distinct from named arithmetic mutant failure.
