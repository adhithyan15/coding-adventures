---
category: Python
---

# Check exact cardinality before allocating validation views

A validator can reject the right input after doing unbounded work: set(mapping) allocates another collection before finding extra keys. Check exact concrete type, then exact cardinality, before constructing a bounded comparison view. Pre-publication review caught this in the eight-head boundary weight planner (#23966). Keep excessive-head controls and requalify corrected source without publishing the vulnerable unpublished implementation history.
