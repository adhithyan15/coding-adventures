# storage-sst-table-index

This standalone adapter encodes an ordered list of opaque separator keys and
typed SST block handles as one LevelDB-style table-index restart block. It uses
the checked block-handle codec for values and the restart-block builder with an
interval of one. That interval makes each index key a restart point.

```go
payload, err := storagessttableindex.Encode([]storagessttableindex.Entry{
	{Key: []byte("separator"), Handle: storagesstblockhandle.Handle{Offset: 128, Size: 4096}},
})
if err != nil {
	return err
}
consume(payload)
```

The encoder preserves caller order and exact key bytes. It does not compare,
sort, or validate separators or referenced extents. Empty input produces the
canonical empty restart block. The returned payload is owned by the caller.
Any invalid handle, entry-count limit, or payload-capacity failure returns a
nil payload and the lower typed error.

Run `sh BUILD` for native tests, coverage, race checks, and vet. Use
`sh BUILD_windows` for the Windows recipe. The package imports only the SST
block-handle and restart-block packages.

`Decode(payload)` validates the complete restart block, then checks its entry
and restart counts before creating a cursor. A nonempty table index must place
every entry at a restart point. Each stored handle must be exactly one
canonical block-handle value, with no trailing bytes. Decode preserves opaque
key order and returns detached keys. Canonical empty input returns a nil entry
slice, and every refusal returns no partial entries.
