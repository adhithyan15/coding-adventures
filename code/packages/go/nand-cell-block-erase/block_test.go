package nandcellblockerase

import (
	"reflect"
	"testing"

	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandwordlineprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program"
)

const safeMaximum = uint64(1<<53 - 1)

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

func erasedWordLine(t *testing.T, seed int) nandwordlineprogram.WordLine {
	t.Helper()
	var cells [8]nandslccell.Cell
	for index := range cells {
		cell, err := nandslccell.New(cellConfig(seed*8 + index))
		if err != nil {
			t.Fatalf("new cell: %v", err)
		}
		cells[index] = cell
	}
	line, err := nandwordlineprogram.New(cells)
	if err != nil {
		t.Fatalf("new word line: %v", err)
	}
	return line
}

func blockAndDB01(t *testing.T, payloads []byte, completed, maximum uint64) (Block, *nandflash.Device) {
	t.Helper()
	lines := make([]nandwordlineprogram.WordLine, len(payloads))
	for index, payload := range payloads {
		line := erasedWordLine(t, index+1)
		programmed, err := line.Program(payload)
		if err != nil {
			t.Fatalf("program line %d: %v", index, err)
		}
		lines[index] = programmed
	}
	block, err := New(lines, completed, maximum)
	if err != nil {
		t.Fatalf("new block: %v", err)
	}
	device, err := nandflash.New(nandflash.Config{
		Geometry:       nandflash.Geometry{Blocks: 1, PagesPerBlock: len(payloads), PageSizeBytes: 1},
		MaxEraseCycles: &maximum,
	})
	if err != nil {
		t.Fatalf("new DB01 device: %v", err)
	}
	for cycle := uint64(0); cycle < completed; cycle++ {
		if err := device.EraseBlock(0); err != nil {
			t.Fatalf("DB01 prior erase %d: %v", cycle, err)
		}
	}
	for page, payload := range payloads {
		if err := device.Program(0, page, []byte{payload}); err != nil {
			t.Fatalf("DB01 program page %d: %v", page, err)
		}
	}
	return block, device
}

func requireSameDB01State(t *testing.T, block Block, device *nandflash.Device) {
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
		t.Fatalf("block shape/wear=(%d,%d), DB01=(%d,%d)", len(observation.Lines), observation.CompletedErases, len(snapshot.Pages[0]), snapshot.EraseCounts[0])
	}
	for lineIndex, line := range observation.Lines {
		lineObservation, err := line.Inspect()
		if err != nil {
			t.Fatalf("line %d inspect: %v", lineIndex, err)
		}
		if lineObservation.Programmed != snapshot.Programmed[0][lineIndex] {
			t.Fatalf("line %d marker=%t, DB01=%t", lineIndex, lineObservation.Programmed, snapshot.Programmed[0][lineIndex])
		}
		value := byte(0xff)
		for cellIndex, cell := range lineObservation.Cells {
			state, err := cell.State()
			if err != nil {
				t.Fatalf("line %d cell %d state: %v", lineIndex, cellIndex, err)
			}
			threshold, err := cell.ThresholdMilliVolts()
			if err != nil {
				t.Fatalf("line %d cell %d threshold: %v", lineIndex, cellIndex, err)
			}
			readBit, err := cell.ReadBit()
			if err != nil {
				t.Fatalf("line %d cell %d read: %v", lineIndex, cellIndex, err)
			}
			if state == nandslccell.Programmed {
				value &^= byte(1 << uint(cellIndex))
			}
			if state == nandslccell.Erased && (threshold < 1000 || threshold > 2000) {
				t.Fatalf("line %d cell %d erased threshold outside range=%d", lineIndex, cellIndex, threshold)
			}
			if state == nandslccell.Programmed && (threshold < 3000 || threshold > 3500) {
				t.Fatalf("line %d cell %d programmed threshold outside range=%d", lineIndex, cellIndex, threshold)
			}
			wantRead := byte(0)
			if threshold < 2500 {
				wantRead = 1
			}
			if readBit != wantRead {
				t.Fatalf("line %d cell %d read=%d want %d", lineIndex, cellIndex, readBit, wantRead)
			}
		}
		if lineObservation.Programmed {
			if snapshot.Pages[0][lineIndex] != fmtHexByte(value) {
				t.Fatalf("line %d value=%s, DB01=%s", lineIndex, fmtHexByte(value), snapshot.Pages[0][lineIndex])
			}
		} else if snapshot.Pages[0][lineIndex] != "ff" {
			t.Fatalf("unprogrammed line %d has DB01 byte %s", lineIndex, snapshot.Pages[0][lineIndex])
		}
	}
}

func fmtHexByte(value byte) string {
	const digits = "0123456789abcdef"
	return string([]byte{digits[value>>4], digits[value&0x0f]})
}

func TestAllBytePatternsEraseAsOneAtomicDB01Block(t *testing.T) {
	for pattern := 0; pattern <= 0xff; pattern++ {
		payloads := make([]byte, 8)
		for index := range payloads {
			payloads[index] = byte(pattern + index*37)
		}
		block, device := blockAndDB01(t, payloads, 1, 3)
		before, err := block.Inspect()
		if err != nil {
			t.Fatal(err)
		}
		beforeSnapshot, err := device.Snapshot()
		if err != nil {
			t.Fatal(err)
		}
		next, err := block.Erase()
		if err != nil {
			t.Fatalf("pattern=0x%02x erase: %v", pattern, err)
		}
		if err := device.EraseBlock(0); err != nil {
			t.Fatalf("DB01 erase pattern=0x%02x: %v", pattern, err)
		}
		requireSameDB01State(t, next, device)
		oldAgain, err := block.Inspect()
		if err != nil || !reflect.DeepEqual(oldAgain, before) {
			t.Fatalf("old block changed after pattern 0x%02x: (%#v,%v)", pattern, oldAgain, err)
		}
		oldSnapshot, err := device.Snapshot()
		if err != nil {
			t.Fatal(err)
		}
		if reflect.DeepEqual(oldSnapshot, beforeSnapshot) {
			t.Fatal("DB01 erase did not change the independent device")
		}
		observation, _ := next.Inspect()
		for index, line := range observation.Lines {
			lineObservation, err := line.Inspect()
			if err != nil || lineObservation.Programmed {
				t.Fatalf("pattern 0x%02x line %d marker=%t err=%v", pattern, index, lineObservation.Programmed, err)
			}
			for cellIndex, cell := range lineObservation.Cells {
				state, err := cell.State()
				if err != nil || state != nandslccell.Erased {
					t.Fatalf("pattern 0x%02x line %d cell %d state=%d err=%v", pattern, index, cellIndex, state, err)
				}
				threshold, err := cell.ThresholdMilliVolts()
				config := cellConfig((index+1)*8 + cellIndex)
				if err != nil || threshold != config.ErasedThresholdMilliVolts {
					t.Fatalf("pattern 0x%02x line %d cell %d erased threshold=%d err=%v, want %d", pattern, index, cellIndex, threshold, err, config.ErasedThresholdMilliVolts)
				}
			}
		}
	}
}

func TestShapeWearAndLowerRefusalPrecedence(t *testing.T) {
	line := erasedWordLine(t, 0)
	if block, err := New(nil, safeMaximum+1, safeMaximum); err != ErrLineCount || !reflect.DeepEqual(block, Block{}) {
		t.Fatalf("empty shape precedence=(%#v,%v)", block, err)
	}
	tooMany := make([]nandwordlineprogram.WordLine, maxLines+1)
	if block, err := New(tooMany, safeMaximum+1, safeMaximum); err != ErrLineCount || !reflect.DeepEqual(block, Block{}) {
		t.Fatalf("large shape precedence=(%#v,%v)", block, err)
	}
	if block, err := New([]nandwordlineprogram.WordLine{line}, 2, 1); err != ErrWear || !reflect.DeepEqual(block, Block{}) {
		t.Fatalf("completed over maximum=(%#v,%v)", block, err)
	}
	if block, err := New([]nandwordlineprogram.WordLine{line}, 0, safeMaximum+1); err != ErrWear || !reflect.DeepEqual(block, Block{}) {
		t.Fatalf("unsafe maximum=(%#v,%v)", block, err)
	}
	if block, err := New([]nandwordlineprogram.WordLine{line, {}}, 0, 1); err != nandwordlineprogram.ErrUnconfigured || !reflect.DeepEqual(block, Block{}) {
		t.Fatalf("line validation=(%#v,%v)", block, err)
	}

	block, err := New([]nandwordlineprogram.WordLine{line}, safeMaximum-1, safeMaximum)
	if err != nil {
		t.Fatal(err)
	}
	last, err := block.Erase()
	if err != nil {
		t.Fatal(err)
	}
	lastObservation, err := last.Inspect()
	if err != nil || lastObservation.CompletedErases != safeMaximum {
		t.Fatalf("maximum transition=(%#v,%v)", lastObservation, err)
	}
	refused, err := last.Erase()
	if err != ErrEraseLimit || !reflect.DeepEqual(refused, last) {
		t.Fatalf("max refusal=(%#v,%v), want original and ErrEraseLimit", refused, err)
	}

	zeroBudget, err := New([]nandwordlineprogram.WordLine{line}, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	if refused, err := zeroBudget.Erase(); err != ErrEraseLimit || !reflect.DeepEqual(refused, zeroBudget) {
		t.Fatalf("zero-budget refusal=(%#v,%v)", refused, err)
	}

	malformed := Block{lines: []nandwordlineprogram.WordLine{line, {}}, maximumErases: 1, configured: true}
	if refused, err := malformed.Erase(); err != nandwordlineprogram.ErrUnconfigured || !reflect.DeepEqual(refused, malformed) {
		t.Fatalf("late lower refusal=(%#v,%v)", refused, err)
	}
	malformedAtLimit := malformed
	malformedAtLimit.completedErases = 1
	if refused, err := malformedAtLimit.Erase(); err != ErrEraseLimit || !reflect.DeepEqual(refused, malformedAtLimit) {
		t.Fatalf("wear must precede lower line refusal=(%#v,%v)", refused, err)
	}
}

func TestInputAndObservationSlicesAreDetached(t *testing.T) {
	line := erasedWordLine(t, 4)
	lines := []nandwordlineprogram.WordLine{line}
	block, err := New(lines, 0, 2)
	if err != nil {
		t.Fatal(err)
	}
	lines[0] = nandwordlineprogram.WordLine{}
	first, err := block.Inspect()
	if err != nil || len(first.Lines) != 1 || first.Lines[0] != line {
		t.Fatalf("input slice was retained: (%#v,%v)", first, err)
	}
	first.Lines[0] = nandwordlineprogram.WordLine{}
	second, err := block.Inspect()
	if err != nil || len(second.Lines) != 1 || second.Lines[0] != line {
		t.Fatalf("observation slice was retained: (%#v,%v)", second, err)
	}
	if observation, err := (Block{}).Inspect(); err != ErrUnconfigured || !reflect.DeepEqual(observation, Observation{}) {
		t.Fatalf("zero Inspect=(%#v,%v)", observation, err)
	}
	if next, err := (Block{}).Erase(); err != ErrUnconfigured || !reflect.DeepEqual(next, Block{}) {
		t.Fatalf("zero Erase=(%#v,%v)", next, err)
	}
}

func TestRepeatedBlankEraseSpendsEveryAllowedCycle(t *testing.T) {
	block, device := blockAndDB01(t, []byte{0xff, 0xff}, 0, 3)
	for cycle := uint64(1); cycle <= 3; cycle++ {
		next, err := block.Erase()
		if err != nil {
			t.Fatalf("blank erase cycle %d: %v", cycle, err)
		}
		if err := device.EraseBlock(0); err != nil {
			t.Fatalf("DB01 blank erase cycle %d: %v", cycle, err)
		}
		block = next
		requireSameDB01State(t, block, device)
	}
	refused, err := block.Erase()
	if err != ErrEraseLimit || !reflect.DeepEqual(refused, block) {
		t.Fatalf("blank exhausted retry=(%#v,%v)", refused, err)
	}
}
