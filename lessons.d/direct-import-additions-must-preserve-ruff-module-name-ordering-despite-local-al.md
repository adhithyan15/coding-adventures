---
category: Python
---

# Direct import additions must preserve Ruff module-name ordering despite local aliases

The raw reference receiver initially passed lint. A later cleanup replaced a
transitive metadata-helper access with a direct envelope-module import, but
inserted that import after the filename module. Ruff correctly rejected I001:
the module names, not their local aliases, determine their order.

Put the envelope import before the filename import and rerun lint after the
final dependency edit. An earlier successful lint run does not cover later
changes, even when they only make an existing dependency explicit.
