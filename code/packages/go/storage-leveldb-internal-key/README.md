# Storage LevelDB Internal Key

This standard-library-only package parses and encodes LevelDB 1.23 internal
keys and applies the comparator's bytewise profile. The key trailer is eight
little-endian bytes: the high 56 bits hold the sequence, and the low byte holds
the value or deletion kind.

```go
wire, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{
    UserKey: []byte("account/7"),
    Sequence: 12,
    Kind: storageleveldbinternalkey.Value,
})
if err != nil {
    return err
}
order, err := storageleveldbinternalkey.Compare(wire, anotherWire)
```

Parsed user bytes borrow from the input with capacity limited to the user-key
extent. Keep the source stable while using a parsed key. Encoded bytes are
owned by the result. Comparison sorts user bytes ascending and then sorts the
packed sequence/kind tag descending, so a value precedes its deletion at the
same sequence.
