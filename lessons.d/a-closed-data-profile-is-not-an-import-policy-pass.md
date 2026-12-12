---
category: Testing & coverage
---

# A closed data profile is not an import policy pass

The first four-view installed fixture reused a valid core-alloc-v1 use packet
from the pure receiver tests. That packet intentionally contained a loaded std
crate and an unresolved declaration: the schema accepted it as honest partial
data, while the independent core import policy correctly refused it.

Use a deliberately policy-satisfying inert nested extern packet for the happy
path, then mutate that snapshot independently to prove the use view's own
policy refuses even when the standalone extern view passes. A supported
profile, valid schema or consistent IDs never means a security policy passed.
