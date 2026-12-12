# NVMe submission ring

This package models the host side of an NVMe submission queue. Host writes
stage commands, ringing the tail doorbell publishes the entire staged batch,
and the device fetches only published commands. One physical slot remains
reserved so equal head and tail positions represent an empty queue.

Run package checks with `sh BUILD` on POSIX or execute each line in
`BUILD_windows` from this directory.
