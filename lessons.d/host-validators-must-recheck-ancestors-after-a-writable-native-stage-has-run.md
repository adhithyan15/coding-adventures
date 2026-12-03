---
category: Security boundaries
---

# Host validators must recheck ancestors after a writable native stage has run

A first SVG validator checked only the final filename before its host-side
read. Even an initially symlink-free staged tree is writable by native tools:
a compromised earlier converter could replace a later input's ancestor with a
link. Check every ancestor again at each host read, open without following the
final link, and verify the opened fd is regular before wrapping it as a stream.
The directory refusal test also caught checking `fstat` after `fdopen`, which
can raise first; close a refused fd explicitly. Native process isolation must
also terminate remaining children before the next host validation, so this
check is not racing a surviving native process.
