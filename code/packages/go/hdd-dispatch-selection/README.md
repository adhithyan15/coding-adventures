# hdd-dispatch-selection

`hdd-dispatch-selection` compares FIFO dispatch with shortest full HDD service
time. Full service includes seek, rotational wait, and transfer ticks. Each
candidate is planned from the same starting head and clock, and equal costs
keep the earlier pending request.

The selector validates policy, pending count, geometry, and candidate addresses
before planning. It is pure: it does not reorder the pending slice or change
media or head state.
