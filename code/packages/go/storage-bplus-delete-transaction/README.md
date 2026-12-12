# B+ delete transaction

`storage-bplus-delete-transaction` captures a B+ catalog route, plans deletion of the selected leaf entry, and passes the exact replacement image through the existing Ready-checkpoint WAL commit. A missing key is a true no-op: it does not publish an empty transaction.

The package assumes the caller serializes operations on the supplied device interval and keeps the query bytes stable during the call. It does not choose a new root or rebalance a leaf; those remain separate tree policies.

Run `sh BUILD` from this directory. The three commands in `BUILD_windows` are equivalent on the repository's Windows command runner.
