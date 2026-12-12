---
category: Security boundaries
---

# Encoded YAML keys can hide actions inside an unchecked flow mapping

A draft action pin guard recognized conventional `uses:` lines and rejected
quoted keys at the start of a line. A new job written as a flow mapping could
still conceal a Unicode-escaped `uses` key inside that mapping, while the
existing expected action counts remained unchanged. Reject unsupported flow
and tagged mappings at their enclosing value, as well as tagged/quoted keys,
aliases and noncanonical reserved-key case. Mutation fixtures must ADD hidden
actions to an otherwise valid workflow; replacing all actions would only test
the easy empty-inventory failure.
