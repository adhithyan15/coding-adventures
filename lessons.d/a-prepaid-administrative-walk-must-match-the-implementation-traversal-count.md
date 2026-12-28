---
category: Compiler / VM / language pipeline
---

# A prepaid administrative walk must match the implementation traversal count

Independent source review found that a new compiler preflight priced two arena /
tree-edge passes but its first pass traversed Choice arms twice: once for local
view depth and again for child copied-view work. Direct/opaque arms did not have
a wrapper allowance that could pay the extra traversal. Exact arithmetic tests
passed because the numeric formula was implemented faithfully; they did not
establish that the implementation's traversals fit that formula.

Combine both accumulations in one checked Choice-arm fold. Preserve the price
constant, typed errors and original admission gates, then refreeze and recheck
source before full qualification. Review concrete loops against each priced
pass; output equality and boundary constants alone do not prove a work model.
