---
category: Compiler / VM / language pipeline
---

# Serialized counter roots need not equal a writer in-memory minimization root set

A bounded retained-data inspection of the independently reviewed strict graph
profile refused an unresolved expression operator. Its tests and review proved
the stricter profile's behavior, not compatibility with that retained input.
The original spec justified serialized-root observability too strongly from
the writer's minimizer.

Pinned LLVM's minimizer visits in-memory Count/FalseCount fields for every
region, while serializers for some kinds emit one or neither field. Those root
sets are distinct; minimization alone does not prove an operator is observable
from serialized terms. This distinction does not by itself establish the exact
cause of the retained refusal. Trace original bytes, raw versus selected
records and producer context before changing a contract.

Keep the strict refusal, unknown values/eligibility and historical result
explicit. Do not invent a default operator, discard definitions, raise bounds
or call a refused inspection passed. Correct only the unsupported scope claim,
then log/prioritize the separate reconciliation work and obtain incremental
review; source-unchanged documentation needs docs/lessons/diff checks, not an
unnecessary repeat of all code tests.
