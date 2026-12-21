---
category: Testing & coverage
---

# Adding a shared corpus case must update native-reader inventory pins

The new D21e source-collection case updated the Python corpus count and all
generated boundary pins, but fresh main also had a Go native-reader inventory
test absent from the original feature shelf. The full uncached Go suite caught
its stale repository-family count of 14 after the new case made 15.

Inspect all current-main corpus inventories when adding a shared fixture.
Update the exact expected family count without relaxing reader classification,
then rerun the real uncached suite rather than claiming focused tests cover it.
