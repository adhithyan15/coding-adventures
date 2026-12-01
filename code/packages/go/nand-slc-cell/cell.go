// Package nandslccell models one idealized binary NAND storage cell.
//
// A cell stores one of two abstract charge states. The state shifts an NMOS
// threshold by a configured millivolt-equivalent amount. A read asks the
// existing transistors package whether the configured gate voltage conducts;
// it does not simulate a NAND string, silicon charge, retention, or disturb.
package nandslccell

import (
	"errors"

	"github.com/adhithyan15/coding-adventures/code/packages/go/transistors"
)

const (
	minMilliVolts int64 = 0
	maxMilliVolts int64 = 5000
)

var (
	ErrVoltageRange        = errors.New("voltage parameter is outside 0..5000 millivolts")
	ErrBandOrder           = errors.New("threshold band minimum exceeds its maximum")
	ErrReadSeparation      = errors.New("read gate must lie strictly between threshold bands")
	ErrErasedThreshold     = errors.New("erased threshold is outside the erased band")
	ErrChargeShift         = errors.New("program charge shift must be positive")
	ErrProgrammedThreshold = errors.New("programmed threshold is outside the programmed band")
	ErrUnconfigured        = errors.New("cell is not configured")
	ErrAlreadyProgrammed   = errors.New("cell is already programmed")
)

// ThresholdBand is an inclusive range of threshold voltages in millivolts.
// Its endpoints are model bounds, not calibrated device distributions.
type ThresholdBand struct {
	MinMilliVolts int64
	MaxMilliVolts int64
}

// Config contains finite teaching-model voltages. The charge shift is an
// equivalent threshold displacement, not a charge measurement in coulombs.
type Config struct {
	ErasedBand                   ThresholdBand
	ProgrammedBand               ThresholdBand
	ErasedThresholdMilliVolts    int64
	ProgramChargeShiftMilliVolts int64
	ReadGateMilliVolts           int64
}

// ChargeState is the cell's complete retained state: erased or programmed.
type ChargeState uint8

const (
	Erased ChargeState = iota
	Programmed
)

// Cell is an immutable-by-convention value. Its fields are private, so every
// state transition returns a new value while old copies remain unchanged.
type Cell struct {
	config     Config
	state      ChargeState
	configured bool
}

// New admits a configuration in a deliberate refusal order. Range and band
// checks happen before any threshold arithmetic or state construction.
func New(config Config) (Cell, error) {
	if !inRange(config.ErasedBand.MinMilliVolts) ||
		!inRange(config.ErasedBand.MaxMilliVolts) ||
		!inRange(config.ProgrammedBand.MinMilliVolts) ||
		!inRange(config.ProgrammedBand.MaxMilliVolts) ||
		!inRange(config.ErasedThresholdMilliVolts) ||
		!inRange(config.ProgramChargeShiftMilliVolts) ||
		!inRange(config.ReadGateMilliVolts) {
		return Cell{}, ErrVoltageRange
	}
	if config.ErasedBand.MinMilliVolts > config.ErasedBand.MaxMilliVolts ||
		config.ProgrammedBand.MinMilliVolts > config.ProgrammedBand.MaxMilliVolts {
		return Cell{}, ErrBandOrder
	}
	if !(config.ErasedBand.MaxMilliVolts < config.ReadGateMilliVolts &&
		config.ReadGateMilliVolts < config.ProgrammedBand.MinMilliVolts) {
		return Cell{}, ErrReadSeparation
	}
	if config.ErasedThresholdMilliVolts < config.ErasedBand.MinMilliVolts ||
		config.ErasedThresholdMilliVolts > config.ErasedBand.MaxMilliVolts {
		return Cell{}, ErrErasedThreshold
	}
	if config.ProgramChargeShiftMilliVolts == 0 {
		return Cell{}, ErrChargeShift
	}

	// Both operands are in 0..5000, so their sum is safe in int64. The
	// resulting threshold must lie in the programmed band's inclusive range.
	programmedThreshold := config.ErasedThresholdMilliVolts + config.ProgramChargeShiftMilliVolts
	if programmedThreshold < config.ProgrammedBand.MinMilliVolts ||
		programmedThreshold > config.ProgrammedBand.MaxMilliVolts {
		return Cell{}, ErrProgrammedThreshold
	}
	return Cell{config: config, state: Erased, configured: true}, nil
}

// State returns the retained charge state. A zero Cell is not configured.
func (cell Cell) State() (ChargeState, error) {
	if !cell.valid() {
		return 0, ErrUnconfigured
	}
	return cell.state, nil
}

// ThresholdMilliVolts returns the threshold selected by the current state.
func (cell Cell) ThresholdMilliVolts() (int64, error) {
	if !cell.valid() {
		return 0, ErrUnconfigured
	}
	if cell.state == Programmed {
		return cell.config.ErasedThresholdMilliVolts + cell.config.ProgramChargeShiftMilliVolts, nil
	}
	return cell.config.ErasedThresholdMilliVolts, nil
}

// ReadBit maps an open channel to bit 1 and cutoff to bit 0. The integer
// inputs are converted to volts only here. At transistor equality the lower
// Go predicate conducts, although valid configurations keep reads strictly
// between both threshold bands.
func (cell Cell) ReadBit() (byte, error) {
	threshold, err := cell.ThresholdMilliVolts()
	if err != nil {
		return 0, err
	}
	transistor := transistors.NewNMOS(&transistors.MOSFETParams{
		Vth: float64(threshold) / 1000.0,
	})
	readGate := float64(cell.config.ReadGateMilliVolts) / 1000.0
	if transistor.IsConducting(readGate) {
		return 1, nil
	}
	return 0, nil
}

// Program shifts the threshold upward and returns the new value. Reprogramming
// is refused atomically, leaving the caller's value unchanged.
func (cell Cell) Program() (Cell, error) {
	if !cell.valid() {
		return Cell{}, ErrUnconfigured
	}
	if cell.state == Programmed {
		return cell, ErrAlreadyProgrammed
	}
	cell.state = Programmed
	return cell, nil
}

// Erase resets the threshold to the configured erased setpoint. Erasing an
// already erased cell is idempotent; DB01 still counts block erases separately.
func (cell Cell) Erase() (Cell, error) {
	if !cell.valid() {
		return Cell{}, ErrUnconfigured
	}
	cell.state = Erased
	return cell, nil
}

func (cell Cell) valid() bool {
	return cell.configured
}

func inRange(value int64) bool {
	return value >= minMilliVolts && value <= maxMilliVolts
}
