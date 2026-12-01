// Package nandcellblockerase groups ordered word lines under one bounded
// block erase count. It is an immutable teaching model, not a device driver.
package nandcellblockerase

import (
	"errors"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandwordlineprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program"
)

const (
	minLines      = 1
	maxLines      = 128
	maxSafeErases = uint64(1<<53 - 1)
)

var (
	ErrLineCount    = errors.New("block must contain 1..128 word lines")
	ErrWear         = errors.New("erase count exceeds the configured safe budget")
	ErrUnconfigured = errors.New("block is not configured")
	ErrEraseLimit   = errors.New("block erase limit reached")
)

// Block owns an ordered set of word-line values and a portable bounded wear
// counter. Its private slice is never exposed by value-copy accessors.
type Block struct {
	lines           []nandwordlineprogram.WordLine
	completedErases uint64
	maximumErases   uint64
	configured      bool
}

// Observation is a detached ordered snapshot of lines and wear bounds.
type Observation struct {
	Lines           []nandwordlineprogram.WordLine
	CompletedErases uint64
	MaximumErases   uint64
}

// New validates shape and wear before inspecting lines in order. Successful
// construction owns a copy of the ordered line values.
func New(lines []nandwordlineprogram.WordLine, completedErases, maximumErases uint64) (Block, error) {
	if len(lines) < minLines || len(lines) > maxLines {
		return Block{}, ErrLineCount
	}
	if maximumErases > maxSafeErases || completedErases > maximumErases {
		return Block{}, ErrWear
	}
	for _, line := range lines {
		if _, err := line.Inspect(); err != nil {
			return Block{}, err
		}
	}
	return Block{
		lines:           append([]nandwordlineprogram.WordLine(nil), lines...),
		completedErases: completedErases,
		maximumErases:   maximumErases,
		configured:      true,
	}, nil
}

// Inspect returns a fresh slice, so callers cannot replace retained lines.
func (block Block) Inspect() (Observation, error) {
	if !block.configured {
		return Observation{}, ErrUnconfigured
	}
	return Observation{
		Lines:           append([]nandwordlineprogram.WordLine(nil), block.lines...),
		CompletedErases: block.completedErases,
		MaximumErases:   block.maximumErases,
	}, nil
}

// Erase resets every cell and each line's one-shot marker, then spends one
// erase cycle. No intermediate line is published if a lower value refuses.
func (block Block) Erase() (Block, error) {
	if !block.configured {
		return Block{}, ErrUnconfigured
	}
	if block.completedErases >= block.maximumErases {
		return block, ErrEraseLimit
	}

	lines := make([]nandwordlineprogram.WordLine, len(block.lines))
	for lineIndex, line := range block.lines {
		observation, err := line.Inspect()
		if err != nil {
			return block, err
		}
		var erased [8]nandslccell.Cell
		for cellIndex, cell := range observation.Cells {
			erased[cellIndex], err = cell.Erase()
			if err != nil {
				return block, err
			}
		}
		lines[lineIndex], err = nandwordlineprogram.New(erased)
		if err != nil {
			return block, err
		}
	}
	return Block{
		lines:           lines,
		completedErases: block.completedErases + 1,
		maximumErases:   block.maximumErases,
		configured:      true,
	}, nil
}
