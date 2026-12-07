# Storage LevelDB Varint

This package handles the unsigned base-128 integers used in LevelDB 1.23
manifest fields. It has no repository or third-party dependencies.

`Append32` and `Append64` use Go's canonical unsigned encoder. `Decode32` and
`Decode64` deliberately follow the pinned LevelDB decoder rather than imposing
canonical spelling: a non-minimal value is accepted, and unused high bits in
the last permitted byte are discarded at the target width. A continued final
byte is `ErrTooLong`; an input ending earlier is `ErrTruncated`. Refusals
return zero value and zero consumed bytes, and a successful decode leaves any
following bytes to its caller.

```go
encoded := storageleveldbvarint.Append64(nil, 300)
value, consumed, err := storageleveldbvarint.Decode64(encoded)
```

The permissive terminal-bit behavior is specific to this compatibility codec.
Canonical SST handles and restart blocks use their own strict formats.
