// Package nandwordlinebyte reads one selected ordinal across eight parallel
// NAND strings and packs their sensed bits in DB01 byte order.
package nandwordlinebyte

import (
	"errors"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandslcstring "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-string"
)

// BitLines is the fixed number of parallel strings contributing one byte.
const BitLines = 8

var ErrStringShape = errors.New("word line requires eight equal-width strings of 1..128 cells")

// Observation contains the packed byte and each string's full diagnostics.
type Observation struct {
	Byte    byte
	Strings [BitLines]nandslcstring.Observation
}

// Sense validates all eight string widths before reading any string. The
// lower series-sense call then owns word-line, pass-voltage, and cell errors.
// Bit line i contributes to byte bit i, matching the DB01 byte convention.
func Sense(strings [BitLines][]nandslccell.Cell, wordLine int64, passMilliVolts int64) (Observation, error) {
	width := len(strings[0])
	if width < 1 || width > 128 {
		return Observation{}, ErrStringShape
	}
	for bitLine := 1; bitLine < BitLines; bitLine++ {
		if len(strings[bitLine]) != width {
			return Observation{}, ErrStringShape
		}
	}

	var observation Observation
	for bitLine := 0; bitLine < BitLines; bitLine++ {
		lower, err := nandslcstring.Sense(strings[bitLine], wordLine, passMilliVolts)
		if err != nil {
			return Observation{}, err
		}
		observation.Strings[bitLine] = lower
		observation.Byte |= lower.Bit << uint(bitLine)
	}
	return observation, nil
}
