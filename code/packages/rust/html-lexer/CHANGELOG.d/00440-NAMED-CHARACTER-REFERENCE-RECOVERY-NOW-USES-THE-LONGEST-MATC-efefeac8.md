- Named character reference recovery now uses the longest matching known
  entity prefix in text and RCDATA, while preserving ambiguous ampersands
  literally in attribute values when the missing-semicolon reference would be
  followed by an ASCII alphanumeric character or `=`.
