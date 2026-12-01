# nand-slc-string (Go)

This package composes the DB03a binary cell into one idealized series string.
The selected position uses its configured cell read gate. Every other position
uses the common pass gate. The path conducts only when every unselected cell's
NMOS pass transistor conducts.

```go
cells := []nandslccell.Cell{selected, passCell, anotherPassCell}
observation, err := nandslcstring.Sense(cells, 0, 3500)
if err != nil {
    panic(err)
}
fmt.Println(observation.SelectedBit, observation.Bit, observation.HasPassBlock)
```

`Sense` accepts widths 1 through 128, validates the selected index and pass
voltage in that order, then checks every cell. A later unconfigured cell returns
the lower `nand-slc-cell.ErrUnconfigured`, even if an earlier pass cell blocks
the string. A blocked result reports the first unselected cutoff index. The
selected cell is never driven by the pass voltage.

Pass equality conducts because the package calls the existing Go
`transistors.NMOS.IsConducting` predicate. All inputs are integer millivolts and
convert to volts only at that lower call. The model has no word-line addressing,
page buffer, analog current, retention, or array timing.

## Validation

Run the commands in `BUILD` from this module directory with Go 1.26.1. The
coverage-guided series oracle can be run with:

```sh
go test -run=^$ -fuzz=FuzzSenseAgainstSeriesModel -fuzztime=100000x -parallel=1
```

The named controls are run separately with:

```sh
python3 tools/check_mutations.py
```
