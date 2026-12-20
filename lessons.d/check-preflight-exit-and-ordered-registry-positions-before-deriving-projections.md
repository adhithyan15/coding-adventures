---
category: Repo policy / workflow reminders
---

# Check preflight exit and ordered registry positions before deriving projections

The D21 fresh-main integration proof incorrectly modeled its existing catalog
row as appended to the boundary list. Its reviewed position was29, and the
merge had correctly kept that position and every upstream row/order/removal.
The assertion stopped before conflict files were seeded. The tool wrapper then
incorrectly started sync without gating on that failed command's exit; sync
refused the still-conflicted digest pin with exit2 before writing projections.

Compare the full original ordered rows and the exact added row at its reviewed
position. Check each command's actual exit before a dependent writer or proof.
Collect both failed results, correct the premise, and rerun every skipped check
before seeding, regenerating or staging the combined registry. Do not treat a
safe downstream refusal as success or as permission to skip the first proof.
