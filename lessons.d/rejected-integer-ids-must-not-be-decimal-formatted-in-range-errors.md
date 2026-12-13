---
category: Python
---

# Rejected integer IDs must not be decimal-formatted in range errors

An embedding lookup correctly compared an arbitrary exact Python integer with
the vocabulary bounds, then interpolated the rejected ID into its `IndexError`.
For signed 5001-digit integers, Python's default 4300-digit string-conversion
guard raised `ValueError` before the promised `IndexError` could be constructed.
The earlier `10**400` test exceeded float range but missed the decimal guard.

Use fixed, bounded error text for rejected integer IDs. Keep the runtime guard
enabled and test both signs through the public API with IDs above its default
limit. Check the exception type and message length; an error-path diagnostic
must not perform an unbounded decimal conversion of the value being rejected.

