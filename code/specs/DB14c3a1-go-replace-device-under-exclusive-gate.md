# DB14c3a1 — Install a restarted storage view under the same gate

Keep waiting operations associated with one exclusive gate while its
owner replaces the device view after a restart. Publish the replacement
only when initialization succeeds and its geometry is unchanged.
[Exclusive device intervals](DB14c3a-go-exclusive-device-interval.md)

Extend Go `storage-exclusive-device`.

```go
type Replacement func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error)

func (gate *Gate) Replace(ctx context.Context, replacement Replacement) error
```

Use the same validation and cancellation order as `Run`, including its
nil context, gate and operation errors. Acquire the same permit and
invoke the callback once with the exact current device and context.
Hold the interval through callback completion, replacement admission and
publication. A callback error leaves the selected device unchanged and
returns the exact error. A panic releases the permit before unwinding
and leaves the selected device unchanged.

Check a successful callback's proposed device using the same typed-nil
and geometry admission as `Open`. Require it to report the geometry
admitted on opening the gate. Use `ErrReplacementGeometry` for a
well-formed but different geometry. Publish the replacement while the
permit is held. A waiting `Run` observes the device selected when it
acquires the permit. It may run on either side of a replacement.

Keep the established `Run` behavior and cancellation semantics. Access
the mutable device binding only while holding the permit. The callback
owns the procedure for obtaining a fresh view of the same storage.
The WAL session handles the application-level fence after effect errors.

Test a restarted timed HDD, entered and canceled waiters, failed and
panicking replacements, exact callback identity, typed nil, and
geometry mismatch. Force overlap between real workers and use the native
race checks to verify publication under the permit. Run both build lists,
offline tidy, vet, 386, guided inputs and named controls for a waiting
reader seeing a stale device or a wrong-geometry device being accepted.
