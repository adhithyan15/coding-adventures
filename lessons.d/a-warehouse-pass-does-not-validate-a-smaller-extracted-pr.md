---
category: Testing & coverage
---

# A warehouse pass does not validate a smaller extracted PR

Extracting the VER35 capability floor from the reviewed warehouse onto current
main exposed lint problems absent from the warehouse: other increments had
already normalized the shared gate's stdlib import order and test import, and
bound a loop-local signature-test capture dictionary. Those fixes were not
part of the floor's cherry-picked commit. Fresh-branch lint caught the gap
before push; apply only the small required fixes and rerun the actual gate
regressions. Test and security-review each assembled PR against its own current
base rather than inheriting the warehouse's aggregate green result.
