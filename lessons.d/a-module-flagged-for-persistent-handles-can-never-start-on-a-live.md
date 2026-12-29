---
category: Compiler / VM / language pipeline
---

# A module flagged for persistent handles can never start on a live Board VM device once runs must start at the validated entry depth

BVM22 step 1 made the runtime refuse a new run unless the operand stack is
at the depth `validate` assumed: 0, or 1 for a module flagged
`FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`. The device-level property test
expected some flagged modules to start, and none ever did.

The reason is in the device, not the rule: `PROGRAM_BEGIN` releases
everything and empties the stack, so after an upload the depth is 0. The
only run that could leave depth 1 for a flagged module is an earlier run of
the same loaded module, which needed depth 1 itself. Before the rule the
flagged module ran on an empty stack and underflowed where it used its
handle, so the flag never worked on the device; the rule only made that
visible.

What to do:

- When a property test's "both sides occur" counter stays at zero, find out
  why before weakening it. Here zero was the correct answer, and the test now
  asserts it, with the reason in a comment.
- Check a validator assumption end to end through every way a value can
  reach the entry state (upload, reset, keep), not just in the runtime.
