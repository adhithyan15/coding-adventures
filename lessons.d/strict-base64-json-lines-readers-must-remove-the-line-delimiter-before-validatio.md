---
category: Testing & coverage
---

# Strict base64 JSON-lines readers must remove the line delimiter before validation

The optional cross-language parity adapter reads one Base64 value per line.
Python's strict Base64 validation rejects the trailing newline if the reader
passes `readline()` output directly to `b64decode(..., validate=True)`. Strip
only the CR/LF record delimiter before decoding; keep strict validation for the
encoded payload itself.
