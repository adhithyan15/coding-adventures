package nandwordlinebyte

import (
	"errors"
	"testing"

	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandslcstring "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-string"
)

const (
	erasedThreshold     = int64(1800)
	programmedThreshold = int64(3200)
	cellReadGate        = int64(2500)
)

type cellModel struct {
	threshold  int64
	programmed bool
	configured bool
}

func cellConfig(erased, programmed int64) nandslccell.Config {
	return nandslccell.Config{
		ErasedBand:                   nandslccell.ThresholdBand{MinMilliVolts: 1000, MaxMilliVolts: 2000},
		ProgrammedBand:               nandslccell.ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
		ErasedThresholdMilliVolts:    erased,
		ProgramChargeShiftMilliVolts: programmed - erased,
		ReadGateMilliVolts:           cellReadGate,
	}
}

func newCell(t *testing.T, erased, programmed int64, isProgrammed bool) nandslccell.Cell {
	t.Helper()
	cell, err := nandslccell.New(cellConfig(erased, programmed))
	if err != nil {
		t.Fatal(err)
	}
	if isProgrammed {
		cell, err = cell.Program()
		if err != nil {
			t.Fatal(err)
		}
	}
	return cell
}

func makeWordLine(t *testing.T, width, selected int, selectedByte byte) ([BitLines][]nandslccell.Cell, [BitLines][]cellModel) {
	t.Helper()
	var strings [BitLines][]nandslccell.Cell
	var model [BitLines][]cellModel
	for bitLine := 0; bitLine < BitLines; bitLine++ {
		strings[bitLine] = make([]nandslccell.Cell, width)
		model[bitLine] = make([]cellModel, width)
		for position := 0; position < width; position++ {
			erased := erasedThreshold
			programmed := programmedThreshold
			isProgrammed := position == selected && selectedByte&(1<<bitLine) == 0
			cell := newCell(t, erased, programmed, isProgrammed)
			strings[bitLine][position] = cell
			threshold := erased
			if isProgrammed {
				threshold = programmed
			}
			model[bitLine][position] = cellModel{threshold: threshold, programmed: isProgrammed, configured: true}
		}
	}
	return strings, model
}

func compareObservation(t *testing.T, got, want Observation) {
	t.Helper()
	if got != want {
		t.Fatalf("observation=%+v, want %+v", got, want)
	}
}

func cloneStrings(source [BitLines][]nandslccell.Cell) [BitLines][]nandslccell.Cell {
	var clone [BitLines][]nandslccell.Cell
	for bitLine := 0; bitLine < BitLines; bitLine++ {
		clone[bitLine] = append([]nandslccell.Cell(nil), source[bitLine]...)
	}
	return clone
}

func compareStrings(t *testing.T, got, want [BitLines][]nandslccell.Cell) {
	t.Helper()
	for bitLine := 0; bitLine < BitLines; bitLine++ {
		if len(got[bitLine]) != len(want[bitLine]) {
			t.Fatalf("bit line %d width changed from %d to %d", bitLine, len(want[bitLine]), len(got[bitLine]))
		}
		for position := range got[bitLine] {
			if got[bitLine][position] != want[bitLine][position] {
				t.Fatalf("bit line %d cell %d changed", bitLine, position)
			}
		}
	}
}

func modelString(cells []cellModel, selected, pass int64) (nandslcstring.Observation, error) {
	if len(cells) < 1 || len(cells) > 128 {
		return nandslcstring.Observation{}, nandslcstring.ErrWidth
	}
	if selected < 0 || selected >= int64(len(cells)) {
		return nandslcstring.Observation{}, nandslcstring.ErrSelectedIndex
	}
	if pass < 0 || pass > 5000 {
		return nandslcstring.Observation{}, nandslcstring.ErrPassVoltage
	}
	var selectedBit byte
	var blocked bool
	var first int64
	for index, cell := range cells {
		if !cell.configured {
			return nandslcstring.Observation{}, nandslccell.ErrUnconfigured
		}
		if int64(index) == selected {
			if !cell.programmed {
				selectedBit = 1
			}
			continue
		}
		if pass < cell.threshold && !blocked {
			blocked = true
			first = int64(index)
		}
	}
	result := nandslcstring.Observation{SelectedBit: selectedBit, Bit: selectedBit}
	if blocked {
		result.HasPassBlock = true
		result.FirstPassBlock = first
		result.Bit = 0
	}
	return result, nil
}

func modelWordLine(strings [BitLines][]cellModel, selected, pass int64) (Observation, error) {
	width := len(strings[0])
	if width < 1 || width > 128 {
		return Observation{}, ErrStringShape
	}
	for bitLine := 1; bitLine < BitLines; bitLine++ {
		if len(strings[bitLine]) != width {
			return Observation{}, ErrStringShape
		}
	}
	var result Observation
	for bitLine := 0; bitLine < BitLines; bitLine++ {
		lower, err := modelString(strings[bitLine], selected, pass)
		if err != nil {
			return Observation{}, err
		}
		result.Strings[bitLine] = lower
		result.Byte |= lower.Bit << uint(bitLine)
	}
	return result, nil
}

func TestEveryByteAcrossMultipleWidthsAndDB01(t *testing.T) {
	for _, width := range []int{1, 4, 128} {
		for value := 0; value <= 0xff; value++ {
			selected := value % width
			strings, model := makeWordLine(t, width, selected, byte(value))
			before := cloneStrings(strings)
			want, err := modelWordLine(model, int64(selected), 5000)
			if err != nil {
				t.Fatal(err)
			}
			got, err := Sense(strings, int64(selected), 5000)
			if err != nil {
				t.Fatalf("width=%d byte=0x%02x: %v", width, value, err)
			}
			if got.Byte != byte(value) {
				t.Fatalf("width=%d selected=%d byte=0x%02x got=0x%02x", width, selected, value, got.Byte)
			}
			compareObservation(t, got, want)
			compareStrings(t, strings, before)

			device, err := nandflash.New(nandflash.Config{
				Geometry: nandflash.Geometry{Blocks: 1, PagesPerBlock: 1, PageSizeBytes: 1},
			})
			if err != nil {
				t.Fatal(err)
			}
			if err := device.Program(0, 0, []byte{got.Byte}); err != nil {
				t.Fatal(err)
			}
			page, err := device.Read(0, 0)
			if err != nil || len(page) != 1 || page[0] != byte(value) {
				t.Fatalf("DB01 width=%d pattern=0x%02x page=%x err=%v", width, value, page, err)
			}
			marked, err := device.IsProgrammed(0, 0)
			if err != nil || !marked {
				t.Fatalf("DB01 marker for 0x%02x=%t err=%v", value, marked, err)
			}
		}
	}
}

func TestProgrammedSelectionAndPassCutoffCrossProduct(t *testing.T) {
	for selectedLine := 0; selectedLine < BitLines; selectedLine++ {
		for blockedLine := 0; blockedLine < BitLines; blockedLine++ {
			var strings [BitLines][]nandslccell.Cell
			for bitLine := 0; bitLine < BitLines; bitLine++ {
				strings[bitLine] = make([]nandslccell.Cell, 3)
				for position := 0; position < 3; position++ {
					programmed := bitLine == selectedLine && position == 1
					if bitLine == blockedLine && (position == 0 || position == 2) {
						programmed = true
					}
					strings[bitLine][position] = newCell(t, erasedThreshold, programmedThreshold, programmed)
				}
			}
			got, err := Sense(strings, 1, 2500)
			if err != nil {
				t.Fatal(err)
			}
			wantByte := byte(0xff) &^ byte(1<<selectedLine) &^ byte(1<<blockedLine)
			if got.Byte != wantByte {
				t.Fatalf("selected line=%d blocked line=%d got=0x%02x want=0x%02x", selectedLine, blockedLine, got.Byte, wantByte)
			}
			for bitLine := 0; bitLine < BitLines; bitLine++ {
				line := got.Strings[bitLine]
				wantSelected := byte(1)
				if bitLine == selectedLine {
					wantSelected = 0
				}
				wantBit := wantSelected
				if bitLine == blockedLine {
					wantBit = 0
				}
				if line.SelectedBit != wantSelected || line.Bit != wantBit {
					t.Fatalf("selected line=%d blocked line=%d output line=%d: %+v", selectedLine, blockedLine, bitLine, line)
				}
				if bitLine == blockedLine {
					if !line.HasPassBlock || line.FirstPassBlock != 0 {
						t.Fatalf("blocked line %d diagnostics=%+v", bitLine, line)
					}
				} else if line.HasPassBlock || line.FirstPassBlock != 0 {
					t.Fatalf("unexpected pass block on line %d: %+v", bitLine, line)
				}
			}
		}
	}
}

func TestShapePrecedesEveryLowerError(t *testing.T) {
	var strings [BitLines][]nandslccell.Cell
	strings[0] = []nandslccell.Cell{{}}
	for bitLine := 1; bitLine < BitLines; bitLine++ {
		strings[bitLine] = []nandslccell.Cell{newCell(t, erasedThreshold, programmedThreshold, false)}
	}
	strings[7] = append(strings[7], newCell(t, erasedThreshold, programmedThreshold, false))
	got, err := Sense(strings, -1, 5001)
	if err != ErrStringShape || got != (Observation{}) {
		t.Fatalf("shape precedence=(%+v,%v), want zero and ErrStringShape", got, err)
	}
}

func TestShapeRejectsZeroAndOverLimitWidth(t *testing.T) {
	for _, width := range []int{0, 129} {
		var strings [BitLines][]nandslccell.Cell
		for bitLine := range strings {
			strings[bitLine] = make([]nandslccell.Cell, width)
		}
		got, err := Sense(strings, -1, -1)
		if err != ErrStringShape || got != (Observation{}) {
			t.Fatalf("width %d returned (%+v,%v), want zero and ErrStringShape", width, got, err)
		}
	}
}

func TestLowerIndexAndPassPrecedenceAndBitLineOrder(t *testing.T) {
	strings, _ := makeWordLine(t, 2, 0, 0xff)
	got, err := Sense(strings, 2, 5001)
	if err != nandslcstring.ErrSelectedIndex || got != (Observation{}) {
		t.Fatalf("index/pass precedence=(%+v,%v), want zero and ErrSelectedIndex", got, err)
	}
	got, err = Sense(strings, 1, 5001)
	if err != nandslcstring.ErrPassVoltage || got != (Observation{}) {
		t.Fatalf("pass error=(%+v,%v), want zero and ErrPassVoltage", got, err)
	}
	got, err = Sense(strings, -1, -1)
	if err != nandslcstring.ErrSelectedIndex || got != (Observation{}) {
		t.Fatalf("negative index/pass precedence=(%+v,%v), want zero and ErrSelectedIndex", got, err)
	}
	got, err = Sense(strings, 0, -1)
	if err != nandslcstring.ErrPassVoltage || got != (Observation{}) {
		t.Fatalf("negative pass error=(%+v,%v), want zero and ErrPassVoltage", got, err)
	}

	strings[3][0] = nandslccell.Cell{}
	strings[6][0] = nandslccell.Cell{}
	got, err = Sense(strings, 0, 5000)
	if err != nandslccell.ErrUnconfigured || got != (Observation{}) {
		t.Fatalf("bit-line error=(%+v,%v), want zero and lower ErrUnconfigured", got, err)
	}
}

func TestUnconfiguredCellOnEachBitLineRefuses(t *testing.T) {
	for unconfiguredLine := 0; unconfiguredLine < BitLines; unconfiguredLine++ {
		strings, _ := makeWordLine(t, 2, 0, 0xff)
		strings[unconfiguredLine][1] = nandslccell.Cell{}
		got, err := Sense(strings, 1, 5000)
		if err != nandslccell.ErrUnconfigured || got != (Observation{}) {
			t.Fatalf("unconfigured line %d returned (%+v,%v)", unconfiguredLine, got, err)
		}
	}
}

func TestLaterBitLineUnconfiguredAfterEarlierCutoffRefuses(t *testing.T) {
	strings, _ := makeWordLine(t, 3, 1, 0xff)
	strings[0][0] = newCell(t, erasedThreshold, programmedThreshold, true)
	strings[7][2] = nandslccell.Cell{}
	got, err := Sense(strings, 1, 2500)
	if err != nandslccell.ErrUnconfigured || got != (Observation{}) {
		t.Fatalf("later unconfigured line returned (%+v,%v), want zero and lower ErrUnconfigured", got, err)
	}
}

func TestSelectedBitIsSuppressedByPassCutoff(t *testing.T) {
	strings, _ := makeWordLine(t, 2, 1, 0xff)
	strings[0][0] = newCell(t, erasedThreshold, programmedThreshold, true)
	got, err := Sense(strings, 1, 2500)
	if err != nil {
		t.Fatal(err)
	}
	if got.Byte != 0xfe {
		t.Fatalf("packed byte got=0x%02x, want=0xfe", got.Byte)
	}
	if got.Strings[0].SelectedBit != 1 || got.Strings[0].Bit != 0 || !got.Strings[0].HasPassBlock {
		t.Fatalf("cutoff line diagnostics=%+v", got.Strings[0])
	}
}

func TestSameWordLineAcrossEveryString(t *testing.T) {
	strings, _ := makeWordLine(t, BitLines, 0, 0xff)
	strings[1][1] = newCell(t, erasedThreshold, programmedThreshold, true)
	got, err := Sense(strings, 0, 5000)
	if err != nil {
		t.Fatal(err)
	}
	if got.Strings[1].SelectedBit != 1 || got.Byte != 0xff {
		t.Fatalf("line 1 selected bit=%d, packed byte=0x%02x; want bit 1 and byte 0xff", got.Strings[1].SelectedBit, got.Byte)
	}
}

func TestLowestPassCutoffOrdinalIsPreserved(t *testing.T) {
	strings, _ := makeWordLine(t, 4, 1, 0xff)
	strings[5][2] = newCell(t, erasedThreshold, programmedThreshold, true)
	got, err := Sense(strings, 1, 2500)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Strings[5].HasPassBlock || got.Strings[5].FirstPassBlock != 2 {
		t.Fatalf("single later cutoff diagnostics=%+v, want index 2", got.Strings[5])
	}
}

func TestNoCutoffDiagnosticsAndDB01AllFFMarker(t *testing.T) {
	strings, _ := makeWordLine(t, 1, 0, 0xff)
	got, err := Sense(strings, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	if got.Byte != 0xff {
		t.Fatalf("one-cell word line byte=0x%02x, want 0xff", got.Byte)
	}
	for bitLine := 0; bitLine < BitLines; bitLine++ {
		if got.Strings[bitLine] != (nandslcstring.Observation{SelectedBit: 1, Bit: 1}) {
			t.Fatalf("one-cell diagnostics at line %d: %+v", bitLine, got.Strings[bitLine])
		}
	}
	device, err := nandflash.New(nandflash.Config{
		Geometry: nandflash.Geometry{Blocks: 1, PagesPerBlock: 1, PageSizeBytes: 1},
	})
	if err != nil {
		t.Fatal(err)
	}
	if err := device.Program(0, 0, []byte{got.Byte}); err != nil {
		t.Fatal(err)
	}
	marked, err := device.IsProgrammed(0, 0)
	if err != nil || !marked {
		t.Fatalf("DB01 all-ff marker=%t err=%v", marked, err)
	}
	if err := device.Program(0, 0, []byte{0xff}); !errors.Is(err, nandflash.ErrProgrammed) {
		t.Fatalf("DB01 second all-ff program=%v", err)
	}
}
