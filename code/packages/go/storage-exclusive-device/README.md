# storage-exclusive-device

`storage-exclusive-device` gives one operation exclusive access to a sequential
block device. A callback can keep the interval across multiple block reads and
writes and through the durability barrier, so page-level read-modify-write work
cannot interleave with another caller using the same gate.

`Open` validates and retains the device without reading or writing blocks.
`Gate.Run` validates the context, waits for the permit with cancellation, checks
the context again after acquiring it, and invokes the callback once with the
original context and current device. `Gate.Replace` uses that same permit to
obtain a fresh device view after restart; it publishes only a non-nil device
with the geometry admitted by `Open`. Both methods release the permit after
return or panic unwinding. Callbacks own cancellation after they start.

```go
gate, err := storageexclusivedevice.Open(device)
if err != nil {
	return err
}
return gate.Run(ctx, func(ctx context.Context, device blockdevicecontract.Device) error {
	// Complete the operation, including its barrier, inside this callback.
	return nil
})
```

Ordering among callers waiting on one gate is unspecified. A waiting operation
uses whichever device binding is selected when it acquires the permit. Replacement
callbacks run while holding that permit and should not recursively call the same
gate. Use a distinct gate for each independently accessed device.

`OpenRecoverable` is an opt-in variant for callers that need to block later
operations after an uncertain write or flush. Its `Run` callback receives a
forwarding device view. A failed attempted write or flush, or a callback error
or panic after an effect attempt, fences subsequent foreground work with
`ErrRecoveryRequired`. Read-only callback errors do not fence the gate. If a
callback swallows a lower write or flush error, `Run` returns the first such
error and still fences the gate.

`RecoverableGate.Recover` holds the same exclusive permit while it asks a
restart callback for a fresh view, validates that view against the originally
opened geometry, and invokes the recovery operation. A failed restart or
candidate admission leaves the previous fence state unchanged. Once recovery
starts, any error or panic keeps the gate fenced and the old device bound. Only
a successful recovery publishes the new device and admits foreground work
again. Restart and recovery callbacks must not recursively enter the same gate.
