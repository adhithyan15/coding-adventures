// Package nandwordlineprogram retains eight binary cells behind one
// program-once word-line marker, mirroring DB01's one-program page contract.
package nandwordlineprogram

import (
	"errors"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
)

const bitLines = 8

var (
	ErrInitialCharge = errors.New("word-line cells must initially be erased")
	ErrUnconfigured  = errors.New("word line is not configured")
	ErrProgrammed    = errors.New("word line has already been programmed")
)

// WordLine is an immutable-by-convention value containing cells and a
// one-shot marker. The marker is independent of the retained byte value.
type WordLine struct {
	cells      [bitLines]nandslccell.Cell
	programmed bool
	configured bool
}

// Observation is a detached value view of the cells and program marker.
type Observation struct {
	Cells      [bitLines]nandslccell.Cell
	Programmed bool
}

// New admits eight configured cells in index order and accepts only the
// erased charge state. Refusal returns a zero word line and the exact lower
// unconfigured error or ErrInitialCharge for the first programmed cell.
func New(cells [bitLines]nandslccell.Cell) (WordLine, error) {
	for _, cell := range cells {
		state, err := cell.State()
		if err != nil {
			return WordLine{}, err
		}
		if state != nandslccell.Erased {
			return WordLine{}, ErrInitialCharge
		}
	}
	return WordLine{cells: cells, configured: true}, nil
}

// Inspect returns a value copy of the retained cells and consumed marker.
func (line WordLine) Inspect() (Observation, error) {
	if !line.configured {
		return Observation{}, ErrUnconfigured
	}
	return Observation{Cells: line.cells, Programmed: line.programmed}, nil
}

// Program changes cells whose payload bits are zero and consumes the marker.
// A lower refusal returns the original complete line. An all-ones payload
// still consumes the marker.
func (line WordLine) Program(payload byte) (WordLine, error) {
	if !line.configured {
		return WordLine{}, ErrUnconfigured
	}
	if line.programmed {
		return line, ErrProgrammed
	}

	next := line
	for index := 0; index < bitLines; index++ {
		if payload&(byte(1)<<uint(index)) != 0 {
			continue
		}
		cell, err := next.cells[index].Program()
		if err != nil {
			return line, err
		}
		next.cells[index] = cell
	}
	next.programmed = true
	return next, nil
}
