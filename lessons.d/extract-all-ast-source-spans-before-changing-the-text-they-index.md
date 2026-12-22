---
category: Python
---

# Extract all AST source spans before changing the text they index

An archive refactor parsed one AST, replaced an earlier function in memory, then used the old line offsets to extract a later function from the modified text. The resulting slice was wrong and the transformation refused before writing. Resolve every old source span from the same immutable input snapshot before applying replacements, and validate unique occurrences before writing.
