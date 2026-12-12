# nand-slc-cell (Go)

`nand-slc-cell` models one idealized binary NAND storage cell. It maps an
abstract erased or programmed charge state to an NMOS threshold and reads one
bit through the existing `transistors.NMOS.IsConducting` method. The model uses
integer millivolts from 0 through 5000 and converts to volts only at that call.
These bounds are teaching-model limits, not silicon calibration.

The read gate sits strictly between the erased and programmed threshold bands.
The Go binary predicate treats threshold equality as conducting. Its source
comments and transistor-spec switching shorthand say “exceeds” and use strict
inequality, while the spec's operating-region formulas and the Go equality test
include equality. This package follows the tested Go predicate. Its valid cell
reads stay strictly between the bands.

```go
config := nandslccell.Config{
    ErasedBand:                   nandslccell.ThresholdBand{MinMilliVolts: 1500, MaxMilliVolts: 2000},
    ProgrammedBand:               nandslccell.ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
    ErasedThresholdMilliVolts:    1800,
    ProgramChargeShiftMilliVolts: 1400,
    ReadGateMilliVolts:           2500,
}
cell, err := nandslccell.New(config)
if err != nil {
    panic(err)
}
bit, err := cell.ReadBit() // erased cell reads as 1
programmed, err := cell.Program()
programmedBit, err := programmed.ReadBit() // programmed cell reads as 0
```

The state is value-oriented: `Program` and `Erase` return new `Cell` values,
and an earlier copy is unchanged. Repeated programming is refused. Erasing an
erased single cell is idempotent; DB01 separately records each successful
block erase.

DB01's logical page marker is distinct from stored bytes. Programming a page
with `0xff` leaves its bytes equal to the erased pattern but consumes its
program-once marker. `EraseBlock` resets bytes and markers together. The test
suite composes eight cells into every byte pattern and compares them with a
real one-page, one-byte `nand-flash.Device`.

The Go transistor comments say the gate voltage “exceeds” the threshold, and
`code/specs/11-transistors.md` uses strict shorthand at lines 118 and 148–152.
Its region equations at lines 164–167 include equality, as do the Go predicate
and its equality test. The admission test pins that existing behavior.

## Validation

Run the commands in `BUILD` from this directory with Go 1.26.1. The optional
coverage-guided campaign is:

```sh
go test -run=^$ -fuzz=FuzzCellAgainstIntegerModel -fuzztime=100000x -parallel=1
```

Named behavior controls are checked separately with:

```sh
python3 tools/check_mutations.py
```
