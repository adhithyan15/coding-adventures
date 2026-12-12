# DB12d6c10c — Serve reads and transactions through one banked WAL session

Open the selected durable checkpoint, then let foreground reads,
commits and epoch advances share one recoverable gate. A failed
storage effect fences the session until it installs a recovered view.
[Banked WAL bootstrap](DB12d6c9d-go-banked-wal-bootstrap.md) · [Recovery dispatch](DB12d6c10a-go-banked-wal-recovery-dispatch.md) · [Effect fence](DB12d6c10b-go-fence-device-after-effect-error.md)

Add Go `storage-wal-frontier-session`.

```go
type Layouts struct {
    Log, Data, Checkpoint, Frontier storagepagelayout.Layout
}
type Session struct { /* private fields */ }

func Open(ctx context.Context, device blockdevicecontract.Device, layouts Layouts) (*Session, storagewalfrontierrecovery.Report, error)
func (session *Session) ReadPage(ctx context.Context, pageID int64) ([]byte, error)
func (session *Session) Commit(ctx context.Context, epoch, txID uint64, images []storagewalpreparecommit.PageImage) (storagewalfrontiercommit.Result, error)
func (session *Session) Advance(ctx context.Context, target uint64) (storagewalfrontierepochadvance.Report, error)
func (session *Session) Recover(ctx context.Context, restart storageexclusivedevice.Replacement) (storagewalfrontierrecovery.Report, error)
```

Open takes ownership of a fresh durable view for the duration of the
session. Admit the device through the recoverable gate, then run its
phase-based recovery with the supplied layouts before returning a
session. Preserve the exact lower report and error on refusal and
return a nil session. For a new device, bootstrap epoch one before
opening. Report a nil or zero-value session with `ErrSession`.

ReadPage opens the checked data pager inside the gate and returns a
detached page. Commit invokes the existing banked commit inside the
same gate using the requested epoch and exact image list. Advance
invokes the existing banked epoch advance under the gate. Preserve
the lower error and every returned receipt. A pending caller refused
before the callback receives a zero result and the gate's exact error.

Recover obtains the next cold view with the supplied restart and uses
phase-based recovery before the gate publishes the view. Preserve the
actual recovery report and exact error. A refusal before recovery
begins has a zero report. Foreground clients access the device only
through the session until it is retired.

Check real queued readers and writers on memory and timed HDD. Include
lost acknowledgements at log, frontier and data stages, a read-only
refusal, epoch reuse, a canceled waiter, two successive recovery cuts
and a successful write after restart. Match exact visible bytes,
durable commit ranks and lower receipts against the independent
history model. Run both build lists, race, vet, tidy, 386, guided
inputs and named controls for bypassing the gate or returning a live
session before recovery finishes.
