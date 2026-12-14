---
category: CI & GitHub Actions
---

# Skipped dynamic job names need native required-context checks

The Books no-op optimization skipped an otherwise validated gate to avoid a
runner allocation. Its public native run49127809148 succeeded, but skipped
check151140557203 retained the literal event-specific job-name expression.
The required `Human Languages Books gate` context was absent on the PR head.
Passing extracted Bash, a predicate model and the workflow badge did not prove
the required native name/app identity or branch-rule acceptance.

Restore the original runner-backed `if: always()` gate through a reviewed
workflow change while retaining actual tuple verification, canonical output
validation and cancellation/missing-step guards. Keep PR/push names separate;
do not accept the literal expression by changing required rules or manufacture
a synthetic success. Updating a workflow needs a new affected PR head; rerunning
the unchanged old workflow does not change its skipped-name behavior.

Qualify optimizations on an actual unrelated PR, as well as selected-work cases:
inspect exact-head check name/app/conclusion and existing protection acceptance.
An absent context is not a healthy skip. Do not generalize this observation to
every skipped job or claim other native/fork/cancellation cases passed.
