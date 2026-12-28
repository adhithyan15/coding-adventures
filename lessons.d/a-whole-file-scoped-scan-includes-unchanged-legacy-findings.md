---
category: Security boundaries
---

# A whole-file scoped scan includes unchanged legacy findings

A D21e CI-repair validation script incorrectly asserted zero findings for the
three native test files. The C# file already contained two environment-mutation
findings in an unrelated legacy test. The scan correctly reported them and
stopped the dependent docs checks; they were not added by the count repair.

Compare the complete current findings with the exact reviewed baseline before
claiming no new violations. Retain those legacy findings explicitly and leave
their code and allowance rows unchanged. Do not lower enforcement or relabel a
whole-file baseline finding as a false positive merely to make the script green.
