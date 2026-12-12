---
category: Testing & coverage
---

# A fixture-specific fake must adapt new invocations before protocol lookup

The native outer-capture tests reused a Docker fake whose `run` handler first
looked up one of six fixed fixture commands. Delegating a malformed-frame case
for the new pilot command reached that lookup and raised `StopIteration`
instead of exercising frame refusal. Adapt the new invocation in the subclass
before the fixture-specific lookup, including its failure modes. Then verify
the actual parser raises the expected domain refusal; an unrelated fake error
is not evidence that a production guard rejected the input.
