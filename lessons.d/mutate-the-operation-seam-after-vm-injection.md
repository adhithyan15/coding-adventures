---
category: Testing & coverage
---

# Mutate the operation seam after VM injection

After a lifecycle accepts an explicit frozen operations value, patching the
module's former VM function name no longer changes the call under test. A
legacy mutant test can then pass without reaching its intended guard. Build a
fresh operations value with the malformed collaborator and pass it through the
same public lifecycle call; keep each invalid result and its expected guard
assertion intact.
