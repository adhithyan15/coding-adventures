package nandcellblockpageread

import (
	"reflect"
	"testing"

	nandcellblockerase "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase"
	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandslcstring "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-string"
	nandwordlinebyte "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-byte"
	nandwordlineprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program"
)

type pageFixture struct {
	block   nandcellblockerase.Block
	device  *nandflash.Device
	rows    [][]nandslccell.Cell
	payload []byte
}

func cellConfig(seed int) nandslccell.Config {
	erased := int64(1300 + (seed*73)%701)
	programmed := int64(3000 + (seed*47)%501)
	return nandslccell.Config{
		ErasedBand:                   nandslccell.ThresholdBand{MinMilliVolts: 1000, MaxMilliVolts: 2000},
		ProgrammedBand:               nandslccell.ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
		ErasedThresholdMilliVolts:    erased,
		ProgramChargeShiftMilliVolts: programmed - erased,
		ReadGateMilliVolts:           2500,
	}
}

func makeFixture(t *testing.T, payload []byte) pageFixture {
	t.Helper()
	rows := make([][]nandslccell.Cell, len(payload))
	lines := make([]nandwordlineprogram.WordLine, len(payload))
	for ordinal, value := range payload {
		var cells [nandwordlinebyte.BitLines]nandslccell.Cell
		for bitLine := range cells {
			cell, err := nandslccell.New(cellConfig(ordinal*nandwordlinebyte.BitLines + bitLine))
			if err != nil {
				t.Fatalf("cell row=%d bit=%d config: %v", ordinal, bitLine, err)
			}
			cells[bitLine] = cell
		}
		line, err := nandwordlineprogram.New(cells)
		if err != nil {
			t.Fatalf("word line %d: %v", ordinal, err)
		}
		line, err = line.Program(value)
		if err != nil {
			t.Fatalf("program word line %d: %v", ordinal, err)
		}
		lines[ordinal] = line
		rows[ordinal] = append([]nandslccell.Cell(nil), cells[:]...)
		for bitLine := 0; bitLine < nandwordlinebyte.BitLines; bitLine++ {
			if value&(byte(1)<<uint(bitLine)) == 0 {
				rows[ordinal][bitLine], err = rows[ordinal][bitLine].Program()
				if err != nil {
					t.Fatalf("program row=%d bit=%d: %v", ordinal, bitLine, err)
				}
			}
		}
	}
	block, err := nandcellblockerase.New(lines, 0, 3)
	if err != nil {
		t.Fatalf("block: %v", err)
	}
	device, err := nandflash.New(nandflash.Config{
		Geometry:       nandflash.Geometry{Blocks: 1, PagesPerBlock: len(payload), PageSizeBytes: 1},
		MaxEraseCycles: pointer(uint64(3)),
	})
	if err != nil {
		t.Fatalf("DB01 device: %v", err)
	}
	for page, value := range payload {
		if err := device.Program(0, page, []byte{value}); err != nil {
			t.Fatalf("DB01 program page %d: %v", page, err)
		}
	}
	return pageFixture{block: block, device: device, rows: rows, payload: append([]byte(nil), payload...)}
}

func pointer[T any](value T) *T { return &value }

func modelRead(rows [][]nandslccell.Cell, page int64, pass int64) (nandwordlinebyte.Observation, error) {
	if len(rows) < 1 || len(rows) > 128 {
		return nandwordlinebyte.Observation{}, nandwordlinebyte.ErrStringShape
	}
	if page < 0 || page >= int64(len(rows)) {
		return nandwordlinebyte.Observation{}, nandslcstring.ErrSelectedIndex
	}
	if pass < 0 || pass > 5000 {
		return nandwordlinebyte.Observation{}, nandslcstring.ErrPassVoltage
	}
	var result nandwordlinebyte.Observation
	for bitLine := 0; bitLine < nandwordlinebyte.BitLines; bitLine++ {
		selectedThreshold, err := rows[page][bitLine].ThresholdMilliVolts()
		if err != nil {
			return nandwordlinebyte.Observation{}, err
		}
		selectedBit := byte(0)
		if selectedThreshold <= 2500 {
			selectedBit = 1
		}
		// The byte reader reports each cell string's selected value and first
		// earlier/later series cutoff separately.
		var hasBlock bool
		var firstBlock int64
		for ordinal, row := range rows {
			if int64(ordinal) == page {
				continue
			}
			threshold, err := row[bitLine].ThresholdMilliVolts()
			if err != nil {
				return nandwordlinebyte.Observation{}, err
			}
			if pass < threshold && !hasBlock {
				hasBlock = true
				firstBlock = int64(ordinal)
			}
		}
		// Build the exact lower diagnostic record through its public scalar
		// shape without reusing its sensing implementation.
		result.Strings[bitLine].SelectedBit = selectedBit
		result.Strings[bitLine].Bit = selectedBit
		if hasBlock {
			result.Strings[bitLine].Bit = 0
			result.Strings[bitLine].HasPassBlock = true
			result.Strings[bitLine].FirstPassBlock = firstBlock
		}
		result.Byte |= result.Strings[bitLine].Bit << uint(bitLine)
	}
	return result, nil
}

func compareRead(t *testing.T, got, want nandwordlinebyte.Observation) {
	t.Helper()
	if got != want {
		t.Fatalf("read observation=%+v want=%+v", got, want)
	}
}

func TestAllBytesAtSelectedRowsMatchDB01AcrossWidths(t *testing.T) {
	for _, width := range []int{1, 5, 8} {
		selected := width / 2
		for value := 0; value <= 0xff; value++ {
			payload := make([]byte, width)
			for index := range payload {
				payload[index] = byte(0x81 + index*29)
			}
			payload[selected] = byte(value)
			fixture := makeFixture(t, payload)
			before, err := fixture.block.Inspect()
			if err != nil {
				t.Fatal(err)
			}
			deviceBefore, err := fixture.device.Snapshot()
			if err != nil {
				t.Fatal(err)
			}
			got, err := Read(fixture.block, int64(selected), 5000)
			if err != nil {
				t.Fatalf("width=%d value=0x%02x: %v", width, value, err)
			}
			page, err := fixture.device.Read(0, selected)
			if err != nil || len(page) != 1 || got.Byte != page[0] {
				t.Fatalf("width=%d value=0x%02x byte=%02x DB01=%x err=%v", width, value, got.Byte, page, err)
			}
			want, err := modelRead(fixture.rows, int64(selected), 5000)
			if err != nil {
				t.Fatal(err)
			}
			compareRead(t, got, want)
			after, err := fixture.block.Inspect()
			if err != nil || !reflect.DeepEqual(before, after) {
				t.Fatalf("Read changed block width=%d value=0x%02x", width, value)
			}
			afterSnapshot, err := fixture.device.Snapshot()
			if err != nil || !reflect.DeepEqual(deviceBefore, afterSnapshot) {
				t.Fatalf("Read changed DB01 snapshot width=%d value=0x%02x", width, value)
			}
		}
	}
}

func TestIndependentColumnTransposeAndLowestPassBlockers(t *testing.T) {
	payload := []byte{0xfe, 0xfc, 0xf8, 0xf0, 0xe0, 0xc0, 0x80, 0xff}
	fixture := makeFixture(t, payload)
	got, err := Read(fixture.block, 7, 2500)
	if err != nil {
		t.Fatal(err)
	}
	if got.Strings[0].HasPassBlock && got.Strings[0].SelectedBit == 1 && got.Byte&1 != 0 {
		t.Fatalf("blocked selected one leaked into byte: byte=0x%02x", got.Byte)
	}
	want, err := modelRead(fixture.rows, 7, 2500)
	if err != nil {
		t.Fatal(err)
	}
	compareRead(t, got, want)
	if got.Byte != 0x80 {
		t.Fatalf("transposed read byte=0x%02x, want 0x80", got.Byte)
	}
	for bitLine := 0; bitLine < 7; bitLine++ {
		stringResult := got.Strings[bitLine]
		if stringResult.SelectedBit != 1 || !stringResult.HasPassBlock || stringResult.FirstPassBlock != int64(bitLine) {
			t.Fatalf("string %d diagnostic=%+v, want selected one blocked first at row %d", bitLine, stringResult, bitLine)
		}
	}
	if got.Strings[7].SelectedBit != 1 || got.Strings[7].HasPassBlock {
		t.Fatalf("string 7 diagnostic=%+v", got.Strings[7])
	}
}

func TestEveryPageAtMaximumWidthAndAddressPrecedence(t *testing.T) {
	payload := make([]byte, 128)
	for index := range payload {
		payload[index] = byte(index*73 + 19)
	}
	fixture := makeFixture(t, payload)
	for page := range payload {
		got, err := Read(fixture.block, int64(page), 5000)
		if err != nil {
			t.Fatalf("page %d: %v", page, err)
		}
		if got.Byte != payload[page] {
			t.Fatalf("page %d byte=0x%02x want 0x%02x", page, got.Byte, payload[page])
		}
	}
	if got, err := Read(fixture.block, -1, -1); err != ErrPage || got != (nandwordlinebyte.Observation{}) {
		t.Fatalf("negative page precedence=(%+v,%v)", got, err)
	}
	if got, err := Read(fixture.block, 128, 5000); err != ErrPage || got != (nandwordlinebyte.Observation{}) {
		t.Fatalf("high page=(%+v,%v)", got, err)
	}
	if got, err := Read(fixture.block, 0, -1); err != nandslcstring.ErrPassVoltage || got != (nandwordlinebyte.Observation{}) {
		t.Fatalf("valid page invalid pass=(%+v,%v)", got, err)
	}
	if got, err := Read(nandcellblockerase.Block{}, -1, -1); err != nandcellblockerase.ErrUnconfigured || got != (nandwordlinebyte.Observation{}) {
		t.Fatalf("block inspection precedence=(%+v,%v)", got, err)
	}
}

func TestWholeBlockEraseAndAllOnesKeepMarkerDistinct(t *testing.T) {
	payload := []byte{0xff, 0x00, 0xa5, 0x5a, 0xff}
	fixture := makeFixture(t, payload)
	for page := range payload {
		got, err := Read(fixture.block, int64(page), 5000)
		if err != nil || got.Byte != payload[page] {
			t.Fatalf("before erase page %d=(%+v,%v), want 0x%02x", page, got, err, payload[page])
		}
	}
	before, _ := fixture.block.Inspect()
	deviceBefore, _ := fixture.device.Snapshot()
	for index, line := range before.Lines {
		lineObservation, err := line.Inspect()
		if err != nil || !lineObservation.Programmed {
			t.Fatalf("line %d marker=%t err=%v", index, lineObservation.Programmed, err)
		}
	}
	next, err := fixture.block.Erase()
	if err != nil {
		t.Fatal(err)
	}
	if err := fixture.device.EraseBlock(0); err != nil {
		t.Fatal(err)
	}
	for page := range payload {
		got, err := Read(next, int64(page), 5000)
		if err != nil || got.Byte != 0xff {
			t.Fatalf("after erase page %d=(%+v,%v), want 0xff", page, got, err)
		}
	}
	oldAgain, _ := fixture.block.Inspect()
	deviceAgain, _ := fixture.device.Snapshot()
	if !reflect.DeepEqual(before, oldAgain) || reflect.DeepEqual(deviceBefore, deviceAgain) {
		t.Fatal("read/erase did not preserve the old modeled block and update DB01 independently")
	}
	newObservation, _ := next.Inspect()
	for index, line := range newObservation.Lines {
		lineObservation, _ := line.Inspect()
		if lineObservation.Programmed {
			t.Fatalf("erased line %d retained one-shot marker", index)
		}
	}
}
