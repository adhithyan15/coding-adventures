---
category: Testing & coverage
---

# Regex example values must follow the actual pattern rather than nearby prose

A manifest validator's old comment described `a-1b` as valid kebab case, but
its regex requires every hyphen-separated segment to start with a lowercase
letter. A new checked-pattern test copied the comment and failed even though
the implementation preserved the regex's actual behavior.

When examples and a pattern disagree, use the old engine as a small bounded
oracle for expected results, correct or remove the stale comment separately,
and derive positive and negative test values from the actual grammar.
