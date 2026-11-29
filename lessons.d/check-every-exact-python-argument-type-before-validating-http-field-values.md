---
category: Python
---

# Check every exact Python argument type before validating HTTP field values

The first HWEB23 value-object version checked the status range before checking
the reason type. With `status_code=99` and `reason=bytearray()`, that produced a
`ValueError`, even though the API contract says type mismatches take precedence
over invalid values. Python's `bool` also passes `isinstance(value, int)`, and
bytes subclasses can carry surprising behavior if accepted as exact wire data.

For a multi-argument API, check the exact built-in type of every argument
before checking any value domain. Then validate status range and reason octets.
Keep the same order in a directly constructed frozen result record and public
encoder. A mixed-invalid pair such as `encode_http10_status_line(99,
bytearray())` should raise `TypeError` first.

