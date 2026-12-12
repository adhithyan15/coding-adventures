# DB03c2 — Program eight SLC cells on one word line

Keep one program-once marker beside eight retained cell values. A program
request changes the cells for the zero bits and consumes the marker. An
all-ones request consumes the marker while the eight cells stay erased.
This mirrors the one-byte DB01 page rule and supplies a state for the later
array block erase.
[Single SLC cell](DB03a-go-nand-slc-cell.md) · [Byte-level NAND](DB01b-nand-flash-go.md)

## Native boundary

Add the pure Go package `nand-word-line-program` using the single-cell
value API. Use DB01 as test evidence.

```go
type WordLine struct { /* retained cells and marker */ }

type Observation struct {
    Cells [8]nandslccell.Cell
    Programmed bool
}

func New(cells [8]nandslccell.Cell) (WordLine, error)
func (line WordLine) Inspect() (Observation, error)
func (line WordLine) Program(payload byte) (WordLine, error)
```

`New` requires eight configured erased cells. Check indices 0 through 7.
Return zero `WordLine` and the exact cell error at a refused position.
A configured cell with programmed charge returns `ErrInitialCharge`.
On success the new line retains the supplied cells and a clear marker.

`Inspect` returns a detached observation. Both methods refuse the zero
`WordLine` with the package's `ErrUnconfigured` and a zero return value.
`Program` checks whether the retained marker is consumed before traversing
cells. If consumed, return the original line and `ErrProgrammed`.

Otherwise program cell i when payload bit i is zero. Retain the other
cell values. If the lower operation refuses, return the original line
and the exact error. After all eight positions succeed, return the new
line with marker set. The source value and earlier observations remain
unchanged. The later array selects a word line, and the later raw media
model supplies physical cuts and block wear.

## Evidence

For each of 256 first payloads, compare byte, marker, cell state, and
threshold with an independent bit model and a real Go DB01 one-byte page.
Cross every first and second payload and check exact consumed refusal with
the original post-first value. Exercise varied configurations across
the eight positions, new state, erased versus accepted all-ones state,
invalid cells and initial charge, exact first-position error, zero value,
and preservation of input and previous observation. Keep named controls
for forgetting the marker on an all-ones payload, reversing bit order,
and accepting a second program. Run both native recipes, offline tidy,
native race/vet, 100,000 structured guided inputs, Linux/386 execution,
and Windows AMD64 compilation.
