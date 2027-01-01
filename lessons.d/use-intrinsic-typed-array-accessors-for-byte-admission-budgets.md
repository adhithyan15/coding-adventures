---
category: TypeScript / JavaScript
---

# Use intrinsic typed-array accessors for byte admission budgets

The first Warrant source admission draft read the caller's view metadata
through ordinary JavaScript properties. Independent review found that the
admission checks needed the actual view brand, backing store, and byte count.

Use the intrinsic typed-array getters to read the view's internal metadata.
Check that the receiver is a byte view with an ordinary ArrayBuffer, then reuse
the captured length for all validation and copy passes. Exercise ordinary views,
Node buffers, subviews, and valid byte views from a different realm.
