# HDD read workload

`hddreadworkload` preflights a bounded batch of requests, then applies one
timed physical read at a time using either FIFO or shortest-service selection.
Reports retain the exact serviced request order, wait ticks, applied timing,
and final disk position. A late failure returns only the successful prefix.
