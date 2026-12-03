---
category: Testing & coverage
---

# Runtime errors point to the opcode start rather than the end of its operands

When pinning the error from a second GPIO-open instruction, I expected the
offset of its final operand byte. The runtime reports the instruction pointer
captured before decoding, so the failure points at the capability-call opcode
instead. The test failed even though slot-capacity rejection happened before
the second HAL open.

Use the opcode's starting byte when asserting `RuntimeError.ip`; count operand
bytes only when checking decoder consumption or the next cursor position.
