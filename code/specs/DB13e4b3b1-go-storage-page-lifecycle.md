# DB13e4b3b1 — Model the lifecycle of one data page

Give one relative page a generation that changes on each new
reservation. Track when that generation becomes reachable, retires,
and becomes available for another reservation. The durable allocator
will encode these states and validate the surrounding WAL effects.
[Page reference check](DB13e4b3a-go-bplus-page-references.md) · [Retirement transaction](DB13e4b2-go-bplus-empty-leaf-retirement-transaction.md)

Add the Go package `storage-page-lifecycle`.

```go
type Phase uint8
const (
    Unallocated Phase = iota
    Reserved
    Live
    Retired
    Reusable
)

type State struct {
    Phase      Phase
    Generation uint64
    Epoch      uint64
    CommitLSN  uint64
}

type Action uint8
const (
    Reserve Action = iota + 1
    Link
    Retire
    MakeReusable
)

type Command struct {
    Action             Action
    ExpectedGeneration uint64
    Epoch              uint64
    CommitLSN          uint64
}

func Validate(state State) error
func Apply(current State, command Command) (State, error)
```

The all-zero state is unallocated. Every other phase has a
generation in 1 through 9,007,199,254,740,991. A retired state
holds the Ready epoch and WAL commit rank of the retirement in
that same positive portable domain. The remaining phases hold
zero epoch and rank. Validate returns nil for a valid state and
`ErrState` otherwise.

| Action | Admitted source | Destination |
| --- | --- | --- |
| Reserve | Unallocated or Reusable | Reserved at the next generation |
| Link | Reserved | Live at the same generation |
| Retire | Live | Retired at the same generation with the supplied Ready epoch and commit rank |
| MakeReusable | Retired | Reusable at the same generation with zero epoch and rank |

Apply calls the state validator first and preserves its error. Check
the action with `ErrAction`, the exact expected generation with
`ErrGeneration`, and the source phase with `ErrTransition` in
that order. Check command epoch and commit rank next with
`ErrBoundary`. A Retire requires both in the positive portable
domain. The other actions require both zero. A Reserve in a
reusable state at the generation limit returns
`ErrGenerationExhausted`. Every refusal returns the original state.

The caller supplies one serialized ownership interval. The durable
allocation layer will verify ownership and page reservation before
linking. It will bind the retirement state and tree edit to one
commit. It will advance from Retired only after validating the
protected references and checkpoint fence and confirming durable
zeroing. This pure state reducer works over one cell and performs
no storage effects.

Compare the transition table with an independent finite oracle
over every phase, invalid fields, generation bounds, stale commands
and exact refusal precedence. Check repeated reserve–link–retire
cycles and a stale command from the prior generation of the same
page. Run both lists, race, vet, tidy, 386, 100,000 guided inputs
and clean controls for a stale generation and the generation ceiling.

## Local verification

Commit `13d2b13f30c` matched 5,764,801 independently crossed state
and command decisions, including 260 admitted transitions. A
separate model ran 1,024 complete lifecycles and checked rejection
of the previous generation. Both lists reached 97.5% statement
coverage. Race, vet, tidy, Linux/386, at least 100,000 guided
executions and both named controls passed. Discovery preserved
6,069 package rows and 6,068 Linux recipes, adding a leaf package.
