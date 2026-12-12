# DB03a — Sense one binary NAND flash cell in Go

Model two retained charge states as two NMOS threshold voltages. In the
erased state the read gate voltage opens the channel, yielding bit 1. In
the programmed state a positive charge shift raises the threshold above
the read voltage, yielding bit 0. The shift is expressed as an equivalent
threshold displacement in millivolts. This is an idealized, single-cell
model. Array selection, wear, retention, and disturbance belong to later
layers.
[Transistors](11-transistors.md) · [Byte-level NAND](DB01b-nand-flash-go.md)

## Native boundary

Add `nand-slc-cell`. Use the Go `transistors.NMOS.IsConducting` predicate
with the configured threshold. It treats gate-to-source voltage equal to
threshold as conducting. Convert each admitted integer millivolt value
to volts by dividing by `1000.0` at that call. The analog drain current
can be zero at the same equality point. The strict band separation below
keeps every valid cell read clear of equality.

The transistor spec uses strict inequality in its operating-region
shorthand and includes equality in its region formulas. The Go predicate
and its equality test define the binary sense behavior used here. The
admission witness checked 120,022 gate/threshold comparisons, including
every equality point from 0 through 5000 mV, and all 256 DB01 byte patterns.

```go
type ThresholdBand struct {
    MinMilliVolts int64
    MaxMilliVolts int64
}

type Config struct {
    ErasedBand                   ThresholdBand
    ProgrammedBand               ThresholdBand
    ErasedThresholdMilliVolts    int64
    ProgramChargeShiftMilliVolts int64
    ReadGateMilliVolts           int64
}

type ChargeState uint8
const (
    Erased ChargeState = iota
    Programmed
)

type Cell struct { /* opaque value */ }

func New(config Config) (Cell, error)
func (cell Cell) State() (ChargeState, error)
func (cell Cell) ThresholdMilliVolts() (int64, error)
func (cell Cell) ReadBit() (byte, error)
func (cell Cell) Program() (Cell, error)
func (cell Cell) Erase() (Cell, error)
```

## Configuration and transitions

Every voltage parameter is in the closed range 0 through 5000 mV. These
are model bounds. `New` returns zero `Cell` on any of the following
refusals, in order.

| Error | Condition |
|---|---|
| `ErrVoltageRange` | Any input voltage is outside the range. |
| `ErrBandOrder` | Either band's minimum exceeds its maximum. |
| `ErrReadSeparation` | The erased maximum, read gate, and programmed minimum are not strictly increasing. |
| `ErrErasedThreshold` | The erased setpoint is outside the erased band. |
| `ErrChargeShift` | The programmed shift is zero. |
| `ErrProgrammedThreshold` | The erased setpoint plus the shift is outside the programmed band. |

The bounded operands make the threshold sum safe before checking its band.
`New` starts an erased cell. `State` returns the retained charge state.
`ThresholdMilliVolts` returns the erased setpoint in `Erased` and that
setpoint plus the configured shift in `Programmed`. `ReadBit` returns 1
for conduction and 0 for cutoff.

`Program` changes an erased cell to programmed. Repeated `Program`
returns the input cell and `ErrAlreadyProgrammed`. `Erase` returns an
erased cell from either state. These operations have value semantics.
On the zero cell every method returns its zero value and
`ErrUnconfigured`.

Programming a DB01 page with `0xff` consumes its page-program marker.
The eight erased bits remain electrically unchanged in this model.
Use DB01 as a test dependency to pin that page-level distinction.

## Evidence

Compare admitted voltages and transitions against an independent integer
model. Cover both bands' inclusive endpoints, adjacent read gates, the
transistor equality case, invalid configuration intersections and exact
error precedence, repeated programming, erased-state idempotence, and
copy isolation. Exercise short exhaustive operation histories and at
least 100,000 coverage-guided inputs that reach valid and invalid
configurations.

For every byte from `0x00` through `0xff`, compose eight cells, program
the zero bits, and put the bit from cell i into byte bit i. Check the
packed byte against a real one-page DB01 device program and read. Assert
the consumed marker and second-program refusal, then compare both erased
results with `0xff`. Pin named controls for wrong sense polarity, an erase
that retains charge, and admission of a read gate on a band boundary.
Run both recipes, offline tidy, race, vet, Linux/386 execution, and
Windows AMD64 test compilation.
