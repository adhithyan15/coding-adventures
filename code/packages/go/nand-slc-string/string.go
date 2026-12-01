// Package nandslcstring senses one selected cell in an idealized NAND series
// string. Every unselected cell acts as a pass transistor controlled by the
// common pass voltage. A single cutoff interrupts the whole path.
package nandslcstring

import (
	"errors"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	"github.com/adhithyan15/coding-adventures/code/packages/go/transistors"
)

var (
	ErrWidth         = errors.New("NAND string width must be between 1 and 128 cells")
	ErrSelectedIndex = errors.New("selected NAND string index is out of range")
	ErrPassVoltage   = errors.New("pass gate voltage must be between 0 and 5000 millivolts")
)

// Observation reports the selected cell and whether an unselected cell cuts
// the series path. FirstPassBlock is meaningful only when HasPassBlock is true,
// including when the first blocked position is index zero.
type Observation struct {
	SelectedBit    byte
	Bit            byte
	HasPassBlock   bool
	FirstPassBlock int64
}

// Sense reads one selected cell while applying the pass voltage to all other
// cells. It validates arguments before touching cells and validates every cell
// even after discovering an earlier cutoff, so an unconfigured later cell is
// never hidden by an electrically blocked path.
func Sense(cells []nandslccell.Cell, selected int64, passMilliVolts int64) (Observation, error) {
	if len(cells) < 1 || len(cells) > 128 {
		return Observation{}, ErrWidth
	}
	if selected < 0 || selected >= int64(len(cells)) {
		return Observation{}, ErrSelectedIndex
	}
	if passMilliVolts < 0 || passMilliVolts > 5000 {
		return Observation{}, ErrPassVoltage
	}

	var selectedBit byte
	var hasPassBlock bool
	var firstPassBlock int64
	passGate := float64(passMilliVolts) / 1000.0
	for index, cell := range cells {
		if int64(index) == selected {
			bit, err := cell.ReadBit()
			if err != nil {
				return Observation{}, err
			}
			selectedBit = bit
			continue
		}

		threshold, err := cell.ThresholdMilliVolts()
		if err != nil {
			return Observation{}, err
		}
		conducts := conductsAtThreshold(passGate, threshold)
		if !conducts && !hasPassBlock {
			hasPassBlock = true
			firstPassBlock = int64(index)
		}
	}

	observation := Observation{
		SelectedBit: selectedBit,
		Bit:         selectedBit,
	}
	if hasPassBlock {
		observation.Bit = 0
		observation.HasPassBlock = true
		observation.FirstPassBlock = firstPassBlock
	}
	return observation, nil
}

// conductsAtThreshold is shared by every unselected cell. Sense converts the
// gate to volts, and this helper converts the stored integer threshold before
// calling the existing NMOS API.
func conductsAtThreshold(gateVolts float64, thresholdMilliVolts int64) bool {
	passTransistor := transistors.NewNMOS(&transistors.MOSFETParams{
		Vth: float64(thresholdMilliVolts) / 1000.0,
	})
	return passTransistor.IsConducting(gateVolts)
}
