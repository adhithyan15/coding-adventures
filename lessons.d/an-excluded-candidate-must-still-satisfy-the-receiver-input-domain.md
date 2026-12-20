---
category: Testing & coverage
---

# An excluded candidate must still satisfy the receiver input domain

After D21e's count repair, Linux job156385269562 on reviewed ae6401 reached
the neutral fixture and C# refused SOURCE_HASH_PATH_INVALID before selection.
The excluded nested/code/... lookalike was outside that receiver's existing
code/ repository-candidate domain; it was not evidence of a selector defect.

Use code/nested/code/... for this inert positive-fixture lookalike, retaining
its expected exclusion and every other candidate/output. Keep the raw-Git
selector's separate outside-prefix control, since it has a different input
contract. Do not weaken native validators or drop negative controls to make
a shared fixture pass. Validate positive premises before claiming exclusion,
and distinguish structural checks from unavailable local native execution.
