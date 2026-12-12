# Go Key-Value Record

`storage-key-value-record` stores opaque key and value bytes in one record with
a little-endian 32-bit key length. Empty components and all byte values are
supported. Encoding and decoding return detached bytes and typed refusals.

Run `sh BUILD` to execute the package tests, coverage, race detector, and vet.
