---
category: Testing & coverage
---

# Negative controls must own fresh nested fixtures or earlier mutations hide later guards

The portable evidence-codec negative-control loop returned a shared nested cache
from its fixture. Removing a required cache field in the first case contaminated
later records: all subsequent cases raised that earlier cache error, so passing
`assertRaises(ValueError)` did not prove the routing/confidence guards ran.

Return a deep copy of each complete fixture. Add a direct isolation assertion,
and check the intended error message for boundary controls. Update all linked
coordinates when constructing a larger-source control: a longer raw source with
an unchanged short window still exercises the short context. Coverage exposed
both gaps before publication; issue #24012 records the repair. No running model,
heldout data or prior private qualified source was changed.
