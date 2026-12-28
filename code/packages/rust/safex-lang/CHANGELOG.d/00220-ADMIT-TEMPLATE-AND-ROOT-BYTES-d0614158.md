# Admit template and root bytes before adapter work

- Treat replacement-template text as a second bounded input: reject it against
  the compiled input-byte limit before scanning or copying it, with a typed
  `InputBytes` error. This also applies when no match would use it.
- Check the root source against the total module-source budget before parsing,
  indexing lines or copying; the per-source ceiling remains independent.
- Test exact small UTF-8, escaped-brace and literal template boundaries, misses,
  and total-source admission preceding syntax parsing.
