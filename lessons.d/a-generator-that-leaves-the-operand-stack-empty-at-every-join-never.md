---
category: Testing & coverage
---

# A generator that leaves the operand stack empty at every join never tests a translator at joins

The BVM25 translator has two duties at a join: make every operand home on the
way in, and forget its picture after code that cannot fall through. A
differential test over thousands of generated programs passed with either duty
removed, because the generator, like a compiler, only jumped with an empty
stack. Review found it with an unstructured generator that jumps wherever the
stack types match.

The same review found image-check rules that no test could tell were gone:
each was masked by a neighbouring rule. Give each rule a test whose bad input
breaks that rule alone (same arity, same tags), and prove it by deleting the
rule in a mutant.
