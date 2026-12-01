# DB05e4c10c3e — Mount a versioned NAND checkpoint and replay its suffix

Complete cold discovery after a qualified predecessor erase cut. Use the
same selected-bank checkpoint, suffix scan and mapping replay as the
established version-one path.
[Checkpoint mount](DB05e4c9c-go-ftl-mount-checkpoint-and-replay.md) ·
[Versioned selection](DB05e4c10c3d-go-ftl-select-after-predecessor-erase-cut.md)

Extend `ftl-checkpoint-bank-mount`.

```go
type VersionedState struct {
    State
    PredecessorGeneration uint64
    PredecessorLeadErases uint64
}

func MountVersioned(area layout.Layout, read reader.ReadPage,
    observe selection.ObserveLeadErase) (VersionedState, error)
```

Call `SelectVersioned` under the caller's stable physical view. Replay
the selected candidate exactly once using the existing mount's cursor,
selected physical suffix, mapping ownership and detached erase-intent
rules. Preserve the selected authority and predecessor fields only on a
complete mount. Both predecessor fields are zero for v1. On every refusal
return the exact error and zero state. In particular, a protected read
refusal in the selected suffix, including an incomplete erase, aborts
mount. The observer is used solely during selected-bank discovery. The
legacy `Mount` keeps its version-one selector and current public behavior.

Cross both bank orientations, actual interrupted predecessor erases and
complete lost-ack erases with a fresh mixed suffix, including both record
families. Check exact callback order, ownership after mapping replay,
retained erase intent order and the next append slot. Include v1 parity,
borrowed storage, no suffix I/O after selection refusal and first suffix
fault precedence. Run both lists, race, vet, tidy, Linux/386, guided inputs
and controls for scanning the predecessor or returning partial mount
evidence after suffix failure. Later composition supplies the controller's
actual stable callbacks and controls erase effects.
