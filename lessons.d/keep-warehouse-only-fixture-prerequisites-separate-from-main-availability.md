---
category: Repo policy / workflow reminders
---

# Keep warehouse-only fixture prerequisites separate from main availability

A fresh source-preservation proof correctly compared six unchanged prerequisites
against the original and selected warehouse inputs. It then incorrectly required
all six to have the same entry on actual main. Five did, but the sixth was the
budget fixture test still waiting in a reviewed warehouse dependency. The proof
stopped on the absent main entry; no code or policy was changed by that check.

Prove every prerequisite against the actual source context it belongs to.
Require exact mode/blob identity across original, selected dependency and final
heads for all six; separately verify the five actual-main entries and explicitly
record that the budget fixture is absent on main. Preserve the dependency and
require its actual merge before delivery. A reviewed shelf, matching test result
or source identity must never silently become a claim of main availability.
