# NVMe queue pair

This package composes one host submission ring and one controller completion
ring. A command ID remains owned while submitted, fetched, and completion-posted;
the host releases it only by successfully polling its completion. The controller
may post fetched commands in any order.

Run checks with `sh BUILD` on POSIX or execute each command in `BUILD_windows`
from this directory.
