# DB07c1 — Observe completions through an NVMe-style phase ring

Model the producer and host consumer of a completion ring.
Leave old entries in their physical slots and use the phase
tag to recognize new entries after wrap.
[Request lifetime model](DB07a-go-storage-io-queue-state.md)

Add the Go package `nvme-completion-ring`.

```go
const MaxDepth = 64

type State struct { /* private fields */ }

type Entry struct {
    CommandID uint16
    Status    uint16
    Phase     bool
}

type View struct {
    Slots        []Entry
    Producer     int
    Consumer     int
    ProducerPhase bool
    ConsumerPhase bool
    Occupied     int
}

func New(depth int) (State, error)
func Post(state State, commandID, status uint16) (State, error)
func Poll(state State) (State, Entry, bool, error)
func Snapshot(state State) (View, error)
```

Require depth one through `MaxDepth` with `ErrDepth`.
Initialize the producer and consumer indexes to zero and both
expected phases to true. Physical slots start with zero values
and false phase. Refuse the uninitialized zero state first in
other operations with `ErrState`.

Post returns `ErrFull` when all slots remain unconsumed.
Otherwise overwrite the producer slot with the command and
status plus the producer phase. Advance the producer index and
toggle its phase only on wrap. Increase occupied count.

Poll checks the phase at the consumer index against the
consumer's expected phase. A mismatch returns the prior state,
zero entry and false with nil error. A match returns the entry,
advances the consumer and toggles its phase on wrap. Keep the
physical slot bytes and decrease occupied count. The consumer
decides from the phase tag. The occupied count limits producer
credits.

Snapshot includes every physical slot and owns its copy. Earlier
states and all refused states remain unchanged. This model
receives command IDs from a later submission/controller layer
that tracks ownership through host consumption.

Compare independent short producer and consumer histories.
Exercise repeated wrap, stale slot rejection, full producer
credits, both phase tags and snapshot detachment. Run both lists,
race, vet, tidy, 386, guided inputs and named controls for ignoring
phase or failing to toggle on wrap.
