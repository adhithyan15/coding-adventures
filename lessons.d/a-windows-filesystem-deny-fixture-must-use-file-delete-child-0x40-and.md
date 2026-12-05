---
category: Cross-platform & Windows BUILD_windows
---

# A Windows filesystem deny fixture must use FILE_DELETE_CHILD 0x40 and verify the materialized ACE

An SDDL token can name a right from another object namespace. In a native lease
regression fixture, the World allow ACE intended to grant filesystem
`FILE_DELETE_CHILD` used `DC`, which encoded the directory-service
`DELETE_CHILD` bit (`0x2`) instead of the filesystem mask (`0x40`). The negative
test therefore passed an ineffective ACL and failed to raise.

Use the exact numeric filesystem mask in the test SDDL, then read the directory's
security descriptor through a scoped native handle. Assert the owner and active
World allow ACE with its exact mask before checking refusal. If an expected
refusal unexpectedly returns a lease owner, register its close before temporary
directory cleanup so the primary assertion is not hidden by a sharing violation.
Do not change production policy merely to make an ineffective fixture pass.
