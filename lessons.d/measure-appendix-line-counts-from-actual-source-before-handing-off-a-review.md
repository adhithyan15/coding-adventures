---
category: Repo policy / workflow reminders
---

# Measure appendix line counts from actual source before handing off a review

A review handoff estimated a dependency appendix at thirty lines. The actual
preserved spec had 116 lines and the completed file had 148: the appended byte
suffix contained thirty-two lines. The reviewer encoded the supplied count and
its proof correctly stopped there, despite the preceding full-prefix and exact
input-identity checks passing. The incorrect metric came from the handoff, not
from a production or preservation failure.

First establish that the new bytes start with the complete original prefix,
then count the actual suffix with the same explicit line convention before
stating a number or asserting it. Bind the measurement to the exact commit.
Prefer exact byte/mode/prefix correspondence for preservation; common counts
are additional observations, not a replacement for identities. Correct an
incorrect count and rerun the real proof without relaxing any substantive
source, lifecycle, policy or qualification requirement.
