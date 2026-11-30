// Package nandcellblockpageread projects retained block rows into eight NAND
// strings and reads one row as a byte.
package nandcellblockpageread

import (
	"errors"

	nandcellblockerase "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase"
	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandwordlinebyte "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-byte"
)

var ErrPage = errors.New("word-line page index is out of range")

// Read transposes the block's rows into eight cell strings and delegates
// selected-row sensing and byte packing to the existing byte reader.
func Read(block nandcellblockerase.Block, page int64, passMilliVolts int64) (nandwordlinebyte.Observation, error) {
	blockObservation, err := block.Inspect()
	if err != nil {
		return nandwordlinebyte.Observation{}, err
	}
	if page < 0 || page >= int64(len(blockObservation.Lines)) {
		return nandwordlinebyte.Observation{}, ErrPage
	}

	var strings [nandwordlinebyte.BitLines][]nandslccell.Cell
	for bitLine := range strings {
		strings[bitLine] = make([]nandslccell.Cell, len(blockObservation.Lines))
	}
	for ordinal, line := range blockObservation.Lines {
		lineObservation, err := line.Inspect()
		if err != nil {
			return nandwordlinebyte.Observation{}, err
		}
		for bitLine, cell := range lineObservation.Cells {
			strings[bitLine][ordinal] = cell
		}
	}
	return nandwordlinebyte.Sense(strings, page, passMilliVolts)
}
