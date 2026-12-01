package nandcellblockpageprogram

import (
	"reflect"
	"testing"

	nandcellblockerase "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase"
	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandwordlineprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program"
)

type fixture struct {
	block   nandcellblockerase.Block
	device  *nandflash.Device
	marked  []bool
	payload []byte
}

func config(seed int) nandslccell.Config {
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

func erasedLine(t *testing.T) nandwordlineprogram.WordLine {
	t.Helper()
	var cells [8]nandslccell.Cell
	for index := range cells {
		cell, err := nandslccell.New(config(index))
		if err != nil {
			t.Fatalf("cell %d: %v", index, err)
		}
		cells[index] = cell
	}
	line, err := nandwordlineprogram.New(cells)
	if err != nil {
		t.Fatal(err)
	}
	return line
}

func buildFixture(t *testing.T, payload []byte, marked []bool, completed, maximum uint64) fixture {
	t.Helper()
	lines := make([]nandwordlineprogram.WordLine, len(payload))
	for page, value := range payload {
		var cells [8]nandslccell.Cell
		for index := range cells {
			cell, err := nandslccell.New(config(page*8 + index))
			if err != nil {
				t.Fatalf("cell page=%d bit=%d: %v", page, index, err)
			}
			cells[index] = cell
		}
		line, err := nandwordlineprogram.New(cells)
		if err != nil {
			t.Fatalf("line %d: %v", page, err)
		}
		if marked[page] {
			line, err = line.Program(value)
			if err != nil {
				t.Fatalf("line %d initial program: %v", page, err)
			}
		}
		lines[page] = line
	}
	block, err := nandcellblockerase.New(lines, completed, maximum)
	if err != nil {
		t.Fatalf("block: %v", err)
	}
	device, err := nandflash.New(nandflash.Config{
		Geometry:       nandflash.Geometry{Blocks: 1, PagesPerBlock: len(payload), PageSizeBytes: 1},
		MaxEraseCycles: &maximum,
	})
	if err != nil {
		t.Fatalf("DB01 device: %v", err)
	}
	for count := uint64(0); count < completed; count++ {
		if err := device.EraseBlock(0); err != nil {
			t.Fatalf("DB01 initial erase: %v", err)
		}
	}
	for page, value := range payload {
		if marked[page] {
			if err := device.Program(0, page, []byte{value}); err != nil {
				t.Fatalf("DB01 initial program page=%d: %v", page, err)
			}
		}
	}
	return fixture{
		block: block, device: device,
		marked: append([]bool(nil), marked...), payload: append([]byte(nil), payload...),
	}
}

func compareBlockWithDB01(t *testing.T, block nandcellblockerase.Block, device *nandflash.Device) {
	t.Helper()
	observation, err := block.Inspect()
	if err != nil {
		t.Fatalf("block inspect: %v", err)
	}
	snapshot, err := device.Snapshot()
	if err != nil {
		t.Fatalf("DB01 snapshot: %v", err)
	}
	if len(observation.Lines) != len(snapshot.Pages[0]) || observation.CompletedErases != snapshot.EraseCounts[0] {
		t.Fatalf("block length/wear=(%d,%d), DB01=(%d,%d)", len(observation.Lines), observation.CompletedErases, len(snapshot.Pages[0]), snapshot.EraseCounts[0])
	}
	for page, line := range observation.Lines {
		lineObservation, err := line.Inspect()
		if err != nil {
			t.Fatalf("line %d inspect: %v", page, err)
		}
		if lineObservation.Programmed != snapshot.Programmed[0][page] {
			t.Fatalf("page %d marker=%t DB01=%t", page, lineObservation.Programmed, snapshot.Programmed[0][page])
		}
		value := byte(0xff)
		for bit, cell := range lineObservation.Cells {
			state, err := cell.State()
			if err != nil {
				t.Fatalf("page %d bit %d: %v", page, bit, err)
			}
			if state == nandslccell.Programmed {
				value &^= byte(1 << uint(bit))
			}
		}
		want := "ff"
		if lineObservation.Programmed {
			want = hexByte(value)
		}
		if snapshot.Pages[0][page] != want {
			t.Fatalf("page %d byte=%s want DB01=%s", page, want, snapshot.Pages[0][page])
		}
	}
}

func hexByte(value byte) string {
	const digits = "0123456789abcdef"
	return string([]byte{digits[value>>4], digits[value&0x0f]})
}

func TestEveryPayloadAtSeveralPositionsMatchesDB01(t *testing.T) {
	for _, width := range []int{1, 5, 8} {
		for page := 0; page < width; page++ {
			for payloadValue := 0; payloadValue <= 0xff; payloadValue++ {
				payloads := make([]byte, width)
				marked := make([]bool, width)
				for index := range payloads {
					payloads[index] = byte(index*61 + 0x31)
					marked[index] = index != page
				}
				payload := byte(payloadValue)
				fixture := buildFixture(t, payloads, marked, 1, 1)
				before, err := fixture.block.Inspect()
				if err != nil {
					t.Fatal(err)
				}
				deviceBefore, err := fixture.device.Snapshot()
				if err != nil {
					t.Fatal(err)
				}
				next, err := Program(fixture.block, int64(page), payload)
				if err != nil {
					t.Fatalf("width=%d page=%d payload=0x%02x: %v", width, page, payload, err)
				}
				if err := fixture.device.Program(0, page, []byte{payload}); err != nil {
					t.Fatalf("DB01 width=%d page=%d payload=0x%02x: %v", width, page, payload, err)
				}
				compareBlockWithDB01(t, next, fixture.device)
				oldAgain, err := fixture.block.Inspect()
				if err != nil || !reflect.DeepEqual(before, oldAgain) {
					t.Fatalf("successful write changed source block width=%d page=%d payload=0x%02x", width, page, payload)
				}
				afterSnapshot, err := fixture.device.Snapshot()
				if err != nil || reflect.DeepEqual(deviceBefore, afterSnapshot) {
					t.Fatalf("DB01 did not record page write width=%d page=%d payload=0x%02x", width, page, payload)
				}
				if before.CompletedErases != 1 {
					t.Fatalf("setup erase count=%d, want 1", before.CompletedErases)
				}
				for index := range before.Lines {
					if index == page {
						continue
					}
					if before.Lines[index] != oldAgain.Lines[index] {
						t.Fatalf("source row %d changed", index)
					}
				}
			}
		}
	}
}

func TestRefusalPrecedenceAndNoMutation(t *testing.T) {
	payload := []byte{0xa5, 0xff, 0x00}
	marked := []bool{true, true, false}
	fixture := buildFixture(t, payload, marked, 0, 0)
	before, err := fixture.block.Inspect()
	if err != nil {
		t.Fatal(err)
	}
	if returned, err := Program(nandcellblockerase.Block{}, -1, 0xff); err != nandcellblockerase.ErrUnconfigured || !reflect.DeepEqual(returned, nandcellblockerase.Block{}) {
		t.Fatalf("zero block precedence=(%#v,%v)", returned, err)
	}
	for _, page := range []int64{-1, 3} {
		returned, err := Program(fixture.block, page, 0)
		if err != ErrPage || !reflect.DeepEqual(returned, fixture.block) {
			t.Fatalf("invalid page %d=(%#v,%v)", page, returned, err)
		}
	}
	returned, err := Program(fixture.block, 1, 0x00)
	if err != nandwordlineprogram.ErrProgrammed || !reflect.DeepEqual(returned, fixture.block) {
		t.Fatalf("already-programmed page=(%#v,%v)", returned, err)
	}
	if got, err := fixture.block.Inspect(); err != nil || !reflect.DeepEqual(got, before) {
		t.Fatalf("refusal changed source block: (%#v,%v)", got, err)
	}
	compareBlockWithDB01(t, fixture.block, fixture.device)
}

func TestAllOnesConsumesMarkerAndEraseThenWriteIsReusable(t *testing.T) {
	payload := []byte{0xff, 0x35, 0x00}
	marked := []bool{false, true, true}
	fixture := buildFixture(t, payload, marked, 0, 2)
	next, err := Program(fixture.block, 0, 0xff)
	if err != nil {
		t.Fatal(err)
	}
	if err := fixture.device.Program(0, 0, []byte{0xff}); err != nil {
		t.Fatal(err)
	}
	compareBlockWithDB01(t, next, fixture.device)
	if refused, err := Program(next, 0, 0xff); err != nandwordlineprogram.ErrProgrammed || !reflect.DeepEqual(refused, next) {
		t.Fatalf("second all-ones write=(%#v,%v)", refused, err)
	}
	erased, err := next.Erase()
	if err != nil {
		t.Fatal(err)
	}
	if err := fixture.device.EraseBlock(0); err != nil {
		t.Fatal(err)
	}
	if err := fixture.device.Program(0, 0, []byte{0x5a}); err != nil {
		t.Fatal(err)
	}
	reprogrammed, err := Program(erased, 0, 0x5a)
	if err != nil {
		t.Fatal(err)
	}
	compareBlockWithDB01(t, reprogrammed, fixture.device)
	oldObservation, _ := fixture.block.Inspect()
	newObservation, _ := reprogrammed.Inspect()
	if oldObservation.Lines[0] == newObservation.Lines[0] || newObservation.CompletedErases != 1 {
		t.Fatal("erase/write history changed an old block or lost wear")
	}
}

func TestProgrammingDoesNotSpendEraseBudget(t *testing.T) {
	for _, counts := range [][2]uint64{{0, 0}, {4, 4}} {
		payloads := []byte{0x00}
		marked := []bool{false}
		fixture := buildFixture(t, payloads, marked, counts[0], counts[1])
		next, err := Program(fixture.block, 0, 0xff)
		if err != nil {
			t.Fatalf("counts=%v: %v", counts, err)
		}
		observation, err := next.Inspect()
		if err != nil || observation.CompletedErases != counts[0] || observation.MaximumErases != counts[1] {
			t.Fatalf("counts=%v result=(%#v,%v)", counts, observation, err)
		}
	}
	line := erasedLine(t)
	maximum := uint64(1<<53 - 1)
	block, err := nandcellblockerase.New([]nandwordlineprogram.WordLine{line}, maximum, maximum)
	if err != nil {
		t.Fatal(err)
	}
	next, err := Program(block, 0, 0xff)
	if err != nil {
		t.Fatalf("portable ceiling program: %v", err)
	}
	observation, err := next.Inspect()
	if err != nil || observation.CompletedErases != maximum || observation.MaximumErases != maximum {
		t.Fatalf("portable ceiling result=(%#v,%v)", observation, err)
	}
}
