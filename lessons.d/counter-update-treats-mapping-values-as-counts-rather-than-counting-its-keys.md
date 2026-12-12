---
category: Python
---

# Counter.update treats mapping values as counts rather than counting its keys

An SVG inventory passed `element.attrib` directly to `Counter.update`, intending
to count attribute names. A mapping means a mapping of item to count to Counter,
so the string attribute values became counts and the next addition failed.
Pass `element.attrib.keys()` when measuring occurrences of names. This matters
when deriving an accepted input grammar from a real corpus: obtain the complete
inventory before declaring a format feature unused.
