---
category: Testing & coverage
---

# C++ assert macros need extra parentheses around comma-containing aggregate comparisons

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
# C++ assert macros need extra parentheses around comma-containing aggregate comparisons

The `assert` macro does not understand C++ braces; the preprocessor treats
commas in an aggregate initializer as macro argument separators. In a check
such as `assert(edge == WeightedEdge{"A", "B", 1.0})`, wrap the whole
expression in another pair of parentheses: `assert((edge == WeightedEdge{...}))`.
This matters in standalone consumer probes as well as package tests.
