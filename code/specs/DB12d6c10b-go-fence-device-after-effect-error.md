# DB12d6c10b — Fence a storage view after an uncertain effect

Block foreground access after a failed write or barrier until a fresh
durable view finishes recovery under the same exclusive permit.
[Device replacement](DB14c3a1-go-replace-device-under-exclusive-gate.md) · [Banked WAL recovery](DB12d6c10a-go-banked-wal-recovery-dispatch.md)

An independent timed HDD run forced the second sector write of a
banked transaction's data page to fail after commit rank 6 was durable.
A reader already waiting on the exclusive gate then received eight
new bytes and eight old bytes from the volatile device. A cold restart
observed the complete old page. Ready recovery applied the durable
transaction and restored the complete new page. The witness passed the
native race check and repeated the actual commit and restart calls.

Extend Go `storage-exclusive-device` with an opt-in recoverable gate.
The caller supplies an admitted durable device and runs complete,
sequential device work inside each callback.

```go
type RecoverableGate struct { /* private fields */ }

func OpenRecoverable(device blockdevicecontract.Device) (*RecoverableGate, error)
func (gate *RecoverableGate) Run(ctx context.Context, operation Operation) error
func (gate *RecoverableGate) Recover(ctx context.Context, restart Replacement, recovery Operation) error
```

Open uses the existing device admission and starts ready. Run and
Recover use the existing context, gate, callback and cancellation
precedence. A nil restart or recovery callback returns `ErrOperation`.
No operation runs before it acquires the exclusive permit.

Run checks the fence under the permit. When fenced, return
`ErrRecoveryRequired` before entering foreground code. Otherwise invoke
the callback with a device view that forwards all block operations and
records each attempted write or flush and the first failure of either.
Fence before releasing the permit when the callback returns an error or
panics after an attempted effect, or any effect fails during a callback
that returns normally. Preserve the callback's exact error, or return
the first lower effect error if the callback returned nil. Propagate
panics and release the permit during unwinding. A failure from a
callback that tried only reads leaves the gate ready.

Recover holds the same permit while calling restart with the exact
currently bound device. The callback obtains a fresh durable view of
the same storage. If it fails, or the proposed device fails the gate's
replacement admission, preserve current binding and fence. Mark the
gate fenced before calling recovery with the proposed device. Only a
successful recovery publishes that device and makes the gate ready.
Preserve the exact failure, or propagate a panic, with the old binding
still fenced. A waiting caller can enter only after this transition.

Reuse gate validation, cancellation and permit code while preserving
the established `Gate` API. Check the actual torn-page witness with
waiting readers before and after recovery. Test repeated recovery
failure, exact factory and callback errors, read-only refusal, effect
failure swallowed by a callback, panic after a staged write, canceled
waiters and geometry refusal before recovery effects. Run both build
lists, race, vet, tidy, 386, guided inputs and named controls for an
early fence release or a missing fence after a failed effect.
