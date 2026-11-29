# B+ tree leaf-chain scan

`Scan` follows persisted leaf links in order, validates each complete leaf, enforces strict key ordering across nonempty leaves, and returns at most the requested entry limit. Empty leaves count toward the 64-page visit bound without changing the previous-key boundary.

Successful entries own the decoded key and value bytes. Any refusal returns nil entries; lookup never writes or flushes the device.

Run `sh BUILD` from this directory.
