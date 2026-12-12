---
category: Security boundaries
---

# Closed instruction grammars must refuse a trailing separator

The first observed-filter decoder could consume the required final instruction
and then a separator ending exactly at the input boundary. Its word count and
normalized program still matched, but the textual grammar was incomplete.
Require another instruction after every separator and add a harmless complete
trace whose filter ends in a comma. Identity equality does not replace strict
transport grammar validation at a trust boundary.
