## Unreleased

- Integrity fix (CWE-664): `append` and `replaceChildren` could move the
  document root under a detached element; removing that element then retired
  the root. Moving the root is now refused.
