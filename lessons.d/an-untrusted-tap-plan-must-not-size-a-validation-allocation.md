---
category: Security boundaries
---

# An untrusted TAP plan must not size a validation allocation

The external negative-control checker parsed a child-written TAP plan count and built `list(range(1, count + 1))` to compare the observed points. A tiny output with a huge plan could make validation allocate according to an untrusted declaration, and parsing thousands of digits could raise because of Python's configurable integer-string limit.

Compare the plan's decimal value with the number of points actually present, then compare each observed position with its one-based ordinal. Do not add an arbitrary suite-count cap or parse the whole untrusted token as an integer. Preserve the checker's accepted leading-zero and Unicode decimal spellings, and keep output-capture limits as a separate resource question.
