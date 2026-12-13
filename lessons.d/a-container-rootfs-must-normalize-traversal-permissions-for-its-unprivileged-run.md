---
category: Security boundaries
---

# A container rootfs must normalize traversal permissions for its unprivileged runtime UID

The runtime capability gate passed its host enforcement/observation checks but
Docker failed before main with `stat /rcg/test: permission denied`. The host
uses a restrictive umask: newly created archive directories and copied build
executables can be `0700`, while the container runs as UID 65534. Importing
those modes faithfully makes the isolated program impossible to start.

### Do differently

Keep the enclosing host scratch directory private. Normalize only the rootfs
that is exported into the container: traversable directories and readable,
executable immutable payloads, without set-id/write bits. Reject links or
special entries instead of following them. Test restrictive modes explicitly
without changing process-global umask during parallel tests, verify source
bytes/permissions and host scratch privacy, and run the real unprivileged
container plus its negative control. A daemon that answers docker info does
not establish that the sandboxed test program actually ran.
