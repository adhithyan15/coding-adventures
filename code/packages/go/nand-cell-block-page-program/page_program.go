// Package nandcellblockpageprogram applies one immutable word-line program to
// an ordered DB03c3 erase block.
package nandcellblockpageprogram

import (
	"errors"

	nandcellblockerase "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase"
)

var ErrPage = errors.New("word-line page index is out of range")

// Program programs one selected row and returns a new block with the original
// wear counts and all other row values retained.
func Program(block nandcellblockerase.Block, page int64, payload byte) (nandcellblockerase.Block, error) {
	observation, err := block.Inspect()
	if err != nil {
		return block, err
	}
	if page < 0 || page >= int64(len(observation.Lines)) {
		return block, ErrPage
	}
	line, err := observation.Lines[page].Program(payload)
	if err != nil {
		return block, err
	}
	observation.Lines[page] = line
	next, err := nandcellblockerase.New(observation.Lines, observation.CompletedErases, observation.MaximumErases)
	if err != nil {
		return block, err
	}
	return next, nil
}
