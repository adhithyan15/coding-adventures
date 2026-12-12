---
category: Security boundaries
---

# A private staging base must be checked before creating it

The candidate staging path must be canonicalized and compared with the checkout,
`/tmp`, `/var/tmp`, and `/run` before creating `.local`, `share`, or any other
ancestor. A relative checkout such as `.` must be resolved to an absolute
nofollow directory handle before overlap checks; errors in path comparison must
refuse staging. Validate every home-path ancestor's owner and write mode, then
verify the run directory name still identifies the held inode when cleaning up.

Before any child has started, an error should remove only the known run tree by
walking its held directory descriptor, and it should report cleanup failures
with the run ID. Once a child may have started or quiescence is unknown, retain
the residue instead of recursively deleting a pathname.
