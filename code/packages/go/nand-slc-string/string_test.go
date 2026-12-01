package nandslcstring

import (
	"testing"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
)

const (
	erasedThresholdMilliVolts     = int64(1800)
	programmedThresholdMilliVolts = int64(3200)
	readGateMilliVolts            = int64(2500)
)

type modelCell struct {
	threshold  int64
	programmed bool
	configured bool
}

func fixtureCell(t *testing.T, programmed bool) nandslccell.Cell {
	t.Helper()
	cell, err := nandslccell.New(cellConfig(erasedThresholdMilliVolts, programmedThresholdMilliVolts))
	if err != nil {
		t.Fatal(err)
	}
	if programmed {
		cell, err = cell.Program()
		if err != nil {
			t.Fatal(err)
		}
	}
	return cell
}

func cellConfig(erased, programmed int64) nandslccell.Config {
	return nandslccell.Config{
		ErasedBand:                   nandslccell.ThresholdBand{MinMilliVolts: 1000, MaxMilliVolts: 2000},
		ProgrammedBand:               nandslccell.ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
		ErasedThresholdMilliVolts:    erased,
		ProgramChargeShiftMilliVolts: programmed - erased,
		ReadGateMilliVolts:           readGateMilliVolts,
	}
}

func builtCells(t *testing.T, threshold []int64, states []bool) ([]nandslccell.Cell, []modelCell) {
	t.Helper()
	cells := make([]nandslccell.Cell, len(states))
	model := make([]modelCell, len(states))
	for index, programmed := range states {
		erasedThreshold := threshold[index]
		programmedThreshold := threshold[index+len(states)]
		cell, err := nandslccell.New(cellConfig(erasedThreshold, programmedThreshold))
		if err != nil {
			t.Fatalf("cell %d config: %v", index, err)
		}
		if programmed {
			cell, err = cell.Program()
			if err != nil {
				t.Fatalf("cell %d Program: %v", index, err)
			}
		}
		cells[index] = cell
		model[index] = modelCell{
			threshold:  erasedThreshold,
			programmed: programmed,
			configured: true,
		}
		if programmed {
			model[index].threshold = programmedThreshold
		}
	}
	return cells, model
}

func compareObservation(t *testing.T, got, want Observation) {
	t.Helper()
	if got != want {
		t.Fatalf("observation=%+v, want %+v", got, want)
	}
}

func modelSense(model []modelCell, selected, pass int64) (Observation, error) {
	if len(model) < 1 || len(model) > 128 {
		return Observation{}, ErrWidth
	}
	if selected < 0 || selected >= int64(len(model)) {
		return Observation{}, ErrSelectedIndex
	}
	if pass < 0 || pass > 5000 {
		return Observation{}, ErrPassVoltage
	}

	var selectedBit byte
	var hasBlock bool
	var firstBlock int64
	for index, cell := range model {
		if !cell.configured {
			return Observation{}, nandslccell.ErrUnconfigured
		}
		if int64(index) == selected {
			if !cell.programmed {
				selectedBit = 1
			}
			continue
		}
		if pass < cell.threshold && !hasBlock {
			hasBlock = true
			firstBlock = int64(index)
		}
	}
	observation := Observation{SelectedBit: selectedBit, Bit: selectedBit}
	if hasBlock {
		observation.HasPassBlock = true
		observation.FirstPassBlock = firstBlock
		observation.Bit = 0
	}
	return observation, nil
}

func TestExhaustiveSeriesAssignmentsWidthsOneThroughEight(t *testing.T) {
	passVoltages := []int64{1799, 1800, 1801, 3199, 3200, 3201}
	for width := 1; width <= 8; width++ {
		assignments := 1 << width
		thresholds := make([]int64, width*2)
		for index := 0; index < width; index++ {
			thresholds[index] = erasedThresholdMilliVolts
			thresholds[index+width] = programmedThresholdMilliVolts
		}
		for assignment := 0; assignment < assignments; assignment++ {
			states := make([]bool, width)
			for index := range states {
				states[index] = assignment&(1<<index) == 0
			}
			cells, model := builtCells(t, thresholds, states)
			before := append([]nandslccell.Cell(nil), cells...)
			for selected := 0; selected < width; selected++ {
				for _, pass := range passVoltages {
					want, wantErr := modelSense(model, int64(selected), pass)
					got, gotErr := Sense(cells, int64(selected), pass)
					if gotErr != wantErr {
						t.Fatalf("width=%d assignment=%08b selected=%d pass=%d error=%v want=%v", width, assignment, selected, pass, gotErr, wantErr)
					}
					compareObservation(t, got, want)
				}
			}
			for index := range cells {
				if cells[index] != before[index] {
					t.Fatalf("Sense changed input cell at width=%d assignment=%08b index=%d", width, assignment, index)
				}
			}
		}
	}
}

func TestHeterogeneousThresholdsUseTheFirstCutoff(t *testing.T) {
	states := []bool{true, true, true, false}
	thresholds := []int64{
		1500, 1600, 1700, 1800,
		3150, 3250, 3100, 3300,
	}
	cells, model := builtCells(t, thresholds, states)
	got, err := Sense(cells, 3, 3200)
	if err != nil {
		t.Fatal(err)
	}
	want, _ := modelSense(model, 3, 3200)
	compareObservation(t, got, want)
	if got.FirstPassBlock != 1 {
		t.Fatalf("first heterogeneous cutoff=%d, want 1", got.FirstPassBlock)
	}
}

func TestFirstOfSeveralPassCutoffs(t *testing.T) {
	cells := []nandslccell.Cell{
		fixtureCell(t, true),
		fixtureCell(t, true),
		fixtureCell(t, true),
		fixtureCell(t, false),
	}
	got, err := Sense(cells, 3, 2500)
	if err != nil {
		t.Fatal(err)
	}
	compareObservation(t, got, Observation{
		SelectedBit:    1,
		Bit:            0,
		HasPassBlock:   true,
		FirstPassBlock: 0,
	})
}

func TestPassThresholdEqualityConducts(t *testing.T) {
	cells := []nandslccell.Cell{fixtureCell(t, false), fixtureCell(t, false)}
	got, err := Sense(cells, 1, erasedThresholdMilliVolts)
	if err != nil {
		t.Fatal(err)
	}
	compareObservation(t, got, Observation{SelectedBit: 1, Bit: 1})
}

func TestSelectedCellUsesItsReadGate(t *testing.T) {
	cells := []nandslccell.Cell{fixtureCell(t, false)}
	got, err := Sense(cells, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	compareObservation(t, got, Observation{SelectedBit: 1, Bit: 1})
}

func TestProgrammedSelectedCellWithConductingPasses(t *testing.T) {
	cells := []nandslccell.Cell{
		fixtureCell(t, false),
		fixtureCell(t, true),
		fixtureCell(t, false),
	}
	got, err := Sense(cells, 1, 5000)
	if err != nil {
		t.Fatal(err)
	}
	compareObservation(t, got, Observation{SelectedBit: 0, Bit: 0})
}

func TestSingleCellIgnoresEveryAdmittedPassVoltage(t *testing.T) {
	for _, programmed := range []bool{false, true} {
		cell := fixtureCell(t, programmed)
		wantBit := byte(1)
		if programmed {
			wantBit = 0
		}
		for _, pass := range []int64{0, 1800, 2500, 3200, 5000} {
			got, err := Sense([]nandslccell.Cell{cell}, 0, pass)
			if err != nil {
				t.Fatal(err)
			}
			compareObservation(t, got, Observation{SelectedBit: wantBit, Bit: wantBit})
		}
	}
}

func TestWidthAndArgumentPrecedence(t *testing.T) {
	cases := []struct {
		name     string
		cells    []nandslccell.Cell
		selected int64
		pass     int64
		want     error
	}{
		{"zero width precedes selected and pass", nil, -1, -1, ErrWidth},
		{"129 width precedes selected and pass", make([]nandslccell.Cell, 129), -1, -1, ErrWidth},
		{"selected precedes pass", []nandslccell.Cell{fixtureCell(t, false)}, 1, 5001, ErrSelectedIndex},
		{"negative selected precedes pass", []nandslccell.Cell{fixtureCell(t, false)}, -1, -1, ErrSelectedIndex},
		{"negative pass", []nandslccell.Cell{fixtureCell(t, false)}, 0, -1, ErrPassVoltage},
		{"high pass", []nandslccell.Cell{fixtureCell(t, false)}, 0, 5001, ErrPassVoltage},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := Sense(test.cells, test.selected, test.pass)
			if err != test.want || got != (Observation{}) {
				t.Fatalf("Sense returned %+v, %v; want zero and %v", got, err, test.want)
			}
		})
	}

	maxWidth := make([]nandslccell.Cell, 128)
	for index := range maxWidth {
		maxWidth[index] = fixtureCell(t, false)
	}
	got, err := Sense(maxWidth, 127, 5000)
	if err != nil {
		t.Fatalf("128-cell string refused: %v", err)
	}
	compareObservation(t, got, Observation{SelectedBit: 1, Bit: 1})
}

func TestUnconfiguredCellAfterCutoffStillRefuses(t *testing.T) {
	cells := []nandslccell.Cell{
		fixtureCell(t, true),
		fixtureCell(t, false),
		{},
	}
	got, err := Sense(cells, 1, 2500)
	if err != nandslccell.ErrUnconfigured || got != (Observation{}) {
		t.Fatalf("Sense after earlier cutoff=(%+v,%v), want zero and lower ErrUnconfigured", got, err)
	}
}

func TestUnconfiguredSelectedCellReturnsLowerError(t *testing.T) {
	cells := []nandslccell.Cell{fixtureCell(t, false), {}}
	got, err := Sense(cells, 1, 5000)
	if err != nandslccell.ErrUnconfigured || got != (Observation{}) {
		t.Fatalf("selected zero cell returned (%+v,%v), want zero and lower ErrUnconfigured", got, err)
	}
}
