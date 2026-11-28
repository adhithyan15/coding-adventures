# storage-register-history

`storage-register-history` checks whether completed operations on one register
can be replayed as a sequential history. It respects each operation's observed
real-time predecessors and requires every `Get` to see the current optional
value. Values distinguish an absent key from a present empty byte string, and
their bytes are compared without text normalization.

`Check` validates the bounded history before searching. It tries ready
operations in input-index order, so the admitted order is the lexicographically
first valid witness. A history with no compatible replay returns the zero
result and no error; malformed input returns a typed, indexed refusal.

```go
result, err := storageregisterhistory.Check(initial, operations)
if err != nil {
	return err
}
if result.Admitted {
	// result.Order is an owned sequence of input indexes.
}
```
