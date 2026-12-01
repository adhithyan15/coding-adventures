# NVMe completion ring

This package models a bounded phase-tagged completion ring as immutable values.
The physical slot array is retained after polling so stale phase tags remain
observable, while producer credits are tracked separately from slot contents.

Run the package checks with `sh BUILD` on POSIX or execute each command in
`BUILD_windows` from this directory.
