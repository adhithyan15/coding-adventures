---
category: Python
---

# A cache whose release is interrupted must close before another model can load

A one-resident expert cache removed its tracked model before calling the supplied
release operation. Its exception handler closed the cache for ordinary Exception,
but KeyboardInterrupt and SystemExit inherit directly from BaseException. If a
release was interrupted, later dispatch could load another model while backend
memory state remained unknown. Security review found this before publication;
#23925 preserves the root cause.

Catch BaseException only around the release operation, mark the owned cache closed
and rethrow the identical interruption. This is cleanup-state protection, not a
reason to swallow cancellation. Owned callback controls must inject both interrupt
types and assert that every later dispatch performs no read or load. The provider
still owns physical cleanup, and a closed logical cache is not proof that memory
was freed.
