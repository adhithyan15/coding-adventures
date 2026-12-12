# DB07c2 — Publish queued NVMe submissions through the tail doorbell

Separate host writes into a submission ring from the tail
position visible to the controller. Check commands around
wrap and preserve batches until the host rings the doorbell.
[Completion phase ring](DB07c1-go-nvme-completion-ring.md)

Add the Go package `nvme-submission-ring`.

```go
const MaxDepth = 64

type Command struct {
    CommandID uint16
    Opcode    uint8
    LBA       uint64
}

type State struct { /* private fields */ }

type View struct {
    Slots        []Command
    HostTail     int
    DoorbellTail int
    DeviceHead   int
    Pending      int
    Visible      int
}

func New(depth int) (State, error)
func HostWrite(state State, command Command) (State, error)
func RingTailDoorbell(state State) (State, error)
func DeviceFetch(state State) (State, Command, bool, error)
func Snapshot(state State) (View, error)
```

Require depth from two through `MaxDepth` with `ErrDepth`.
Use a zeroed ring and three zero indexes. Check that each
input state is initialized with `ErrState` before other
decisions. Command fields travel through the ring exactly.

Reserve one slot so head and tail equality denotes an empty
ring. Pending counts staged and published commands. HostWrite
returns `ErrFull` at depth minus one pending commands. Otherwise
write the host slot, advance its tail with wrap and leave the
doorbell tail unchanged.

RingTailDoorbell publishes every staged command by moving the
visible tail to the host tail. Repeating it without a host
write preserves the state. DeviceFetch returns a zero command,
false and nil error when the visible tail equals the device
head. Otherwise return the command at the head, advance the
head with wrap and leave its old physical slot bytes intact.

Snapshot returns detached slots, all three indexes and the
pending and visible counts. State transitions preserve earlier
states. Controller command spec checks and ID ownership belong
to a later composition that also consumes completion entries.

Compare every short write, doorbell and fetch history against
an independent queue. Exercise capacity, batches, repeated
wrap, stale slots and exact raw command fields. Run both lists,
race, vet, tidy, 386, guided inputs, and named controls for
fetching staged work or overbooking the reserved slot.
