package nandwordlineprogram

import (
	"testing"

	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
)

type modelCell struct {
	erasedThreshold     int64
	programmedThreshold int64
	programmed          bool
	configured          bool
	initiallyProgrammed bool
}

func configFor(seed int) nandslccell.Config {
	erased := int64(1400 + (seed*71)%601)
	programmed := int64(3000 + (seed*53)%501)
	return nandslccell.Config{
		ErasedBand:                   nandslccell.ThresholdBand{MinMilliVolts: 1000, MaxMilliVolts: 2000},
		ProgrammedBand:               nandslccell.ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
		ErasedThresholdMilliVolts:    erased,
		ProgramChargeShiftMilliVolts: programmed - erased,
		ReadGateMilliVolts:           2500,
	}
}

func newErasedCell(t *testing.T, seed int) nandslccell.Cell {
	t.Helper()
	cell, err := nandslccell.New(configFor(seed))
	if err != nil {
		t.Fatalf("new erased cell %d: %v", seed, err)
	}
	return cell
}

func initialLine(t *testing.T) (WordLine, [bitLines]nandslccell.Cell, [bitLines]modelCell) {
	t.Helper()
	var cells [bitLines]nandslccell.Cell
	var model [bitLines]modelCell
	for index := 0; index < bitLines; index++ {
		config := configFor(index)
		cells[index] = newErasedCell(t, index)
		model[index] = modelCell{
			erasedThreshold:     config.ErasedThresholdMilliVolts,
			programmedThreshold: config.ErasedThresholdMilliVolts + config.ProgramChargeShiftMilliVolts,
			configured:          true,
		}
	}
	line, err := New(cells)
	if err != nil {
		t.Fatal(err)
	}
	return line, cells, model
}

func checkAgainstModel(t *testing.T, observation Observation, model [bitLines]modelCell, payload byte, programmed bool) {
	t.Helper()
	if observation.Programmed != programmed {
		t.Fatalf("marker=%t, want %t", observation.Programmed, programmed)
	}
	for index, cell := range observation.Cells {
		state, err := cell.State()
		if err != nil {
			t.Fatalf("cell %d State: %v", index, err)
		}
		wantProgrammed := programmed && payload&(byte(1)<<uint(index)) == 0
		wantState := nandslccell.Erased
		wantThreshold := model[index].erasedThreshold
		if wantProgrammed {
			wantState = nandslccell.Programmed
			wantThreshold = model[index].programmedThreshold
		}
		if state != wantState {
			t.Fatalf("cell %d state=%d, want %d", index, state, wantState)
		}
		threshold, err := cell.ThresholdMilliVolts()
		if err != nil || threshold != wantThreshold {
			t.Fatalf("cell %d threshold=%d err=%v, want %d", index, threshold, err, wantThreshold)
		}
		wantBit := byte(0)
		if 2500 >= wantThreshold {
			wantBit = 1
		}
		bit, err := cell.ReadBit()
		if err != nil || bit != wantBit {
			t.Fatalf("cell %d read bit=%d err=%v, want %d", index, bit, err, wantBit)
		}
	}
}

func TestNewRequiresConfiguredErasedCellsInIndexOrder(t *testing.T) {
	_, cells, _ := initialLine(t)
	programmed, err := cells[5].Program()
	if err != nil {
		t.Fatal(err)
	}
	cells[5] = programmed
	cells[3] = nandslccell.Cell{}
	line, err := New(cells)
	if err != nandslccell.ErrUnconfigured || line != (WordLine{}) {
		t.Fatalf("first refusal at index 3 returned (%#v,%v), want zero and lower ErrUnconfigured", line, err)
	}

	cells[3] = newErasedCell(t, 3)
	programmed, err = cells[3].Program()
	if err != nil {
		t.Fatal(err)
	}
	cells[3] = programmed
	cells[5] = nandslccell.Cell{}
	line, err = New(cells)
	if err != ErrInitialCharge || line != (WordLine{}) {
		t.Fatalf("first charge refusal at index 3 returned (%#v,%v), want zero and ErrInitialCharge", line, err)
	}
}

func TestZeroValueMethodsReturnZeroAndUnconfigured(t *testing.T) {
	var line WordLine
	if observation, err := line.Inspect(); observation != (Observation{}) || err != ErrUnconfigured {
		t.Fatalf("Inspect()=(%#v,%v)", observation, err)
	}
	if next, err := line.Program(0xff); next != (WordLine{}) || err != ErrUnconfigured {
		t.Fatalf("Program()=(%#v,%v)", next, err)
	}
}

func TestEveryFirstPayloadMatchesCellModelAndDB01(t *testing.T) {
	initial, sourceCells, model := initialLine(t)
	for payloadValue := 0; payloadValue <= 0xff; payloadValue++ {
		payload := byte(payloadValue)
		line, err := initial.Program(payload)
		if err != nil {
			t.Fatalf("payload 0x%02x: %v", payload, err)
		}
		observation, err := line.Inspect()
		if err != nil {
			t.Fatal(err)
		}
		checkAgainstModel(t, observation, model, payload, true)
		for index := range sourceCells {
			if sourceCells[index] != initial.cells[index] {
				t.Fatalf("source cell %d changed after payload 0x%02x", index, payload)
			}
		}
		if old, err := initial.Inspect(); err != nil || old.Programmed {
			t.Fatalf("initial line changed after payload 0x%02x: (%#v,%v)", payload, old, err)
		}

		device, err := nandflash.New(nandflash.Config{
			Geometry: nandflash.Geometry{Blocks: 1, PagesPerBlock: 1, PageSizeBytes: 1},
		})
		if err != nil {
			t.Fatal(err)
		}
		if err := device.Program(0, 0, []byte{payload}); err != nil {
			t.Fatalf("DB01 Program(0x%02x): %v", payload, err)
		}
		page, err := device.Read(0, 0)
		if err != nil || len(page) != 1 || page[0] != payload {
			t.Fatalf("DB01 Read(0x%02x)=%x err=%v", payload, page, err)
		}
		marked, err := device.IsProgrammed(0, 0)
		if err != nil || !marked {
			t.Fatalf("DB01 marker after 0x%02x=%t err=%v", payload, marked, err)
		}
	}
}

func TestAllOrderedFirstAndSecondPayloadPairsRefuse(t *testing.T) {
	initial, _, _ := initialLine(t)
	for first := 0; first <= 0xff; first++ {
		afterFirst, err := initial.Program(byte(first))
		if err != nil {
			t.Fatalf("first payload 0x%02x: %v", first, err)
		}
		beforeSecond, err := afterFirst.Inspect()
		if err != nil || !beforeSecond.Programmed {
			t.Fatalf("first payload 0x%02x inspect=(%#v,%v)", first, beforeSecond, err)
		}
		for second := 0; second <= 0xff; second++ {
			got, err := afterFirst.Program(byte(second))
			if err != ErrProgrammed || got != afterFirst {
				t.Fatalf("first=0x%02x second=0x%02x returned (%#v,%v), want unchanged and ErrProgrammed", first, second, got, err)
			}
		}
		afterSecond, err := afterFirst.Inspect()
		if err != nil || afterSecond != beforeSecond {
			t.Fatalf("second payload changed first result for 0x%02x", first)
		}
	}
}

func TestAllOnesConsumesMarkerAndLeavesAllCellsErased(t *testing.T) {
	initial, _, model := initialLine(t)
	line, err := initial.Program(0xff)
	if err != nil {
		t.Fatal(err)
	}
	observation, err := line.Inspect()
	if err != nil {
		t.Fatal(err)
	}
	checkAgainstModel(t, observation, model, 0xff, true)
	for index, cell := range observation.Cells {
		state, _ := cell.State()
		if state != nandslccell.Erased {
			t.Fatalf("all-ones payload charged cell %d", index)
		}
	}
	if next, err := line.Program(0xff); next != line || err != ErrProgrammed {
		t.Fatalf("second all-ones payload returned (%#v,%v), want original and ErrProgrammed", next, err)
	}
}

func TestInspectObservationIsDetachedAndStable(t *testing.T) {
	line, _, _ := initialLine(t)
	before, err := line.Inspect()
	if err != nil {
		t.Fatal(err)
	}
	before.Cells[0] = nandslccell.Cell{}
	before.Programmed = true
	after, err := line.Inspect()
	if err != nil {
		t.Fatal(err)
	}
	if after.Programmed || after.Cells[0] == (nandslccell.Cell{}) {
		t.Fatal("mutating an observation changed the retained line")
	}
	programmed, err := line.Program(0x00)
	if err != nil {
		t.Fatal(err)
	}
	oldAgain, err := line.Inspect()
	if err != nil || oldAgain.Programmed {
		t.Fatalf("programming result changed an old inspection: (%#v,%v)", oldAgain, err)
	}
	if programmed == line {
		t.Fatal("program returned the original line")
	}
}

func TestLowerCellRefusalReturnsOriginalLine(t *testing.T) {
	var cells [bitLines]nandslccell.Cell
	for index := range cells {
		cells[index] = newErasedCell(t, index)
	}
	programmed, err := cells[3].Program()
	if err != nil {
		t.Fatal(err)
	}
	cells[3] = programmed
	line := WordLine{cells: cells, configured: true}
	got, err := line.Program(0x00)
	if err != nandslccell.ErrAlreadyProgrammed || got != line {
		t.Fatalf("lower refusal returned (%#v,%v), want unchanged line and exact ErrAlreadyProgrammed", got, err)
	}
}
