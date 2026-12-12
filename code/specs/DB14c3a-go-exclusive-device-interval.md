# DB14c3a — Hold a sequential device across one storage operation

Give the first concurrent storage callers an exclusive interval that
can span several block calls and a durability barrier. A caller can
use the same interval for a whole-page read-modify-write or a WAL
operation.
[Parallel worker batches](DB14c2-go-parallel-worker-execution.md)

Add the Go package `storage-exclusive-device`.

```go
type Gate struct { /* private fields */ }
type Operation func(context.Context, blockdevicecontract.Device) error

func Open(device blockdevicecontract.Device) (*Gate, error)
func (gate *Gate) Run(ctx context.Context, operation Operation) error
```

Open a gate for a nonnil block device, including a check for typed
nil. Refuse absent devices with `ErrDevice`. Validate its reported
geometry and preserve the lower error. Opening performs no block
reads, writes or barriers.

Run validates a nonnil context, including typed nil, with
`ErrContext`. Then reject a nil or zero-value gate with `ErrGate`
and a nil operation with `ErrOperation`. Check the context before
waiting. Acquire one exclusive permit or return the exact context
error when canceled. Immediately after acquiring, check the context
again and release the permit on cancellation without invoking the
callback.

Invoke the operation once with the original context and device.
Keep the permit until it returns or unwinds during a panic, then
release it. Return the exact operation error. A running operation
handles context cancellation and may finish successfully. Ordering
among waiting callers is unspecified.

Share one gate per device and access the device only inside its
gate once it has concurrent callers. Finish all device work within
the callback. A callback that needs a later interval on the same gate schedules
it after returning. Successful lower barriers retain
their existing durability meaning.

Use the parallel harness and the real memory block device with the
checked pager. Force a read-modify-write to overlap with other
callers and compare the final complete page after a durable restart.
Exercise canceled waiters, context and device identity, callback
failure and panics, and independence of gates for separate devices.
Run both lists, race, vet, tidy, 386, guided inputs, and named
controls for losing exclusivity or missing cancellation.
