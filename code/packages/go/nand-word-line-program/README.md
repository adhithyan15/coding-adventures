# nand-word-line-program (Go)

This package retains eight `nand-slc-cell` values behind one word-line
program-once marker. A zero payload bit programs the matching cell. A one bit
leaves that cell erased. The operation returns a new value and does not modify
the input line or an earlier inspection result.

```go
var cells [8]nandslccell.Cell
// Initialize every cell with nandslccell.New before creating the line.
line, err := nandwordlineprogram.New(cells)
if err != nil {
    panic(err)
}
line, err = line.Program(0xa5)
if err != nil {
    panic(err)
}
view, err := line.Inspect()
fmt.Printf("consumed=%t\n", view.Programmed)
```

`New` requires every cell to be configured and erased, checking indices in
ascending order. `Program` checks the word-line marker before touching cells.
If a lower cell refuses, the original full line is returned. Programming
`0xff` leaves all eight cells erased while consuming the marker, just as DB01
marks an all-ones page as programmed even though its bytes match erased media.

## Validation

Run the commands in `BUILD` from this module directory with Go 1.26.1. The
structured coverage-guided oracle is:

```sh
go test -run=^$ -fuzz=FuzzProgramWordLineAgainstByteModel -fuzztime=100000x -parallel=1
```

The three named controls are run separately with:

```sh
python3 tools/check_mutations.py
```
