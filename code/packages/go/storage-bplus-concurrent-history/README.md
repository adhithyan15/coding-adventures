# storage-bplus-concurrent-history

This verification package runs concurrent lookups and WAL-backed upserts
through the B+ root catalog on both memory and sparse timed-HDD devices. It
seeds one root leaf, forces overlapping calls with channels, and records each
client's invocation interval around its complete gated operation. The
storage-history fuzzer varies initial absence/presence, values (including
present-empty), worker order, Put positions, and a cold-restart boundary while
executing the real catalog and propagated root-transaction calls.

After each bounded batch, the fixture cold-reopens twice, checks the catalog
still names the original root leaf, scans the exact WAL sequence, and compares
the final lookup with the bounded single-key history model. Timed-HDD tests cut
before the first WAL write and after WAL acknowledgement but before the first
data write, then compare old/new recovered values and manifests. A separate
omitted-commit control removes an acknowledged commit slot and verifies that
the uncommitted suffix does not become visible.
