---
category: Security boundaries
---

# Cross-check independent termination records before composing diagnostics

The installed capture composition initially checked a successful subject frame
and a complete trace separately. A normal terminal trace could still report a
different exit status. Completeness of both records does not prove they agree.
Compare the independently captured subject status with the trace terminal status
before returning the composed diagnostic, and test a complete contradictory
trace. Preserve framing and capability semantics as separate claims afterward.
