---
category: Testing & coverage
---

# A field-line fixture's field-value bytes begin after the first colon

In HWEB29's positive field-line vectors, one `value_hex` copied the colon
delimiter into the expected value even though the wire correctly placed it
before the value. The independent parser oracle caught the mismatch during the
first package BUILD.

When a fixture stores both a complete wire and projected fields, derive or
independently check the name and value using the first colon position. The
value begins at the byte immediately after that first colon; any later colons
belong to the value. Keep a vector such as `A::\r\n` to make this boundary
visible.
