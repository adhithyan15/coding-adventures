## Unreleased

- Fix (CWE-672): `connected` was still called for an element that an earlier
  callback in the same append or upgrade had removed or moved out of the
  document. Such elements are now skipped.
