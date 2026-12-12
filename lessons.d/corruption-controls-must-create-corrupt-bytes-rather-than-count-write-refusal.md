---
category: Testing & coverage
---

# Corruption controls must create corrupt bytes rather than count write refusal

CAS02 publishes read-only objects. The first negative test tried to overwrite
one and stopped at PermissionError before it made any corrupt bytes. That is a
write-protection observation, not evidence that later verified reads reject
tampering. In the private temporary fixture only, explicitly grant the test
owner write access, alter the object and then require cold restore to refuse.
Keep production permissions and no-repair behavior unchanged.
