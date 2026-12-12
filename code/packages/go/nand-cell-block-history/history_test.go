package nandcellblockhistory

import (
	"reflect"
	"testing"

	nandcellblockerase "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase"
	nandcellblockpageprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-page-program"
	nandcellblockpageread "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-page-read"
	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
	nandwordlinebyte "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-byte"
	nandwordlineprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program"
)

const passVoltage = int64(5000)

type operationKind uint8

const (
	readOperation operationKind = iota
	programOperation
	eraseOperation
)

type operation struct {
	kind    operationKind
	page    int64
	payload byte
}

type modelState struct {
	bytes   []byte
	markers []bool
	wear    uint64
	maximum uint64
}

func cellConfig(seed int) nandslccell.Config {
	erased := int64(1000 + seed*15)
	programmed := int64(3000 + seed*7)
	return nandslccell.Config{
		ErasedBand:                   nandslccell.ThresholdBand{MinMilliVolts: 1000, MaxMilliVolts: 2000},
		ProgrammedBand:               nandslccell.ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
		ErasedThresholdMilliVolts:    erased,
		ProgramChargeShiftMilliVolts: programmed - erased,
		ReadGateMilliVolts:           2500,
	}
}

func initialState(t *testing.T, width int, maximum uint64) (nandcellblockerase.Block, *nandflash.Device, modelState) {
	t.Helper()
	lines := make([]nandwordlineprogram.WordLine, width)
	for page := range lines {
		var cells [nandwordlinebyte.BitLines]nandslccell.Cell
		for bit := range cells {
			cell, err := nandslccell.New(cellConfig(page*nandwordlinebyte.BitLines + bit))
			if err != nil {
				t.Fatalf("cell page=%d bit=%d: %v", page, bit, err)
			}
			cells[bit] = cell
		}
		line, err := nandwordlineprogram.New(cells)
		if err != nil {
			t.Fatalf("line %d: %v", page, err)
		}
		lines[page] = line
	}
	block, err := nandcellblockerase.New(lines, 0, maximum)
	if err != nil {
		t.Fatalf("block: %v", err)
	}
	device, err := nandflash.New(nandflash.Config{
		Geometry:       nandflash.Geometry{Blocks: 1, PagesPerBlock: width, PageSizeBytes: 1},
		MaxEraseCycles: &maximum,
	})
	if err != nil {
		t.Fatalf("DB01 device: %v", err)
	}
	state := modelState{
		bytes:   make([]byte, width),
		markers: make([]bool, width),
		maximum: maximum,
	}
	for page := range state.bytes {
		state.bytes[page] = 0xff
	}
	assertEntireState(t, block, device, state)
	return block, device, state
}

func assertEntireState(t *testing.T, block nandcellblockerase.Block, device *nandflash.Device, model modelState) {
	t.Helper()
	blockObservation, err := block.Inspect()
	if err != nil {
		t.Fatalf("block inspect: %v", err)
	}
	if len(blockObservation.Lines) != len(model.bytes) || blockObservation.CompletedErases != model.wear || blockObservation.MaximumErases != model.maximum {
		t.Fatalf("block shape/wear=(%d,%d,%d), model=(%d,%d)", len(blockObservation.Lines), blockObservation.CompletedErases, blockObservation.MaximumErases, len(model.bytes), model.wear)
	}
	db01, err := device.Snapshot()
	if err != nil {
		t.Fatalf("DB01 snapshot: %v", err)
	}
	if len(db01.Pages) != 1 || len(db01.Pages[0]) != len(model.bytes) || db01.EraseCounts[0] != model.wear {
		t.Fatalf("DB01 shape/wear=(%d,%d), model=(%d,%d)", len(db01.Pages[0]), db01.EraseCounts[0], len(model.bytes), model.wear)
	}
	for page, line := range blockObservation.Lines {
		lineObservation, err := line.Inspect()
		if err != nil {
			t.Fatalf("page %d line inspect: %v", page, err)
		}
		if lineObservation.Programmed != model.markers[page] || lineObservation.Programmed != db01.Programmed[0][page] {
			t.Fatalf("page %d marker model=%t block=%t DB01=%t", page, model.markers[page], lineObservation.Programmed, db01.Programmed[0][page])
		}
		var actual byte = 0xff
		for bit, cell := range lineObservation.Cells {
			state, err := cell.State()
			if err != nil {
				t.Fatalf("page %d bit %d state: %v", page, bit, err)
			}
			wantProgrammed := model.markers[page] && model.bytes[page]&(byte(1)<<uint(bit)) == 0
			wantState := nandslccell.Erased
			config := cellConfig(page*nandwordlinebyte.BitLines + bit)
			wantThreshold := config.ErasedThresholdMilliVolts
			if wantProgrammed {
				wantState = nandslccell.Programmed
				wantThreshold += config.ProgramChargeShiftMilliVolts
			}
			if state != wantState {
				t.Fatalf("page %d bit %d state=%d model=%d", page, bit, state, wantState)
			}
			threshold, err := cell.ThresholdMilliVolts()
			if err != nil || threshold != wantThreshold {
				t.Fatalf("page %d bit %d threshold=%d err=%v model=%d", page, bit, threshold, err, wantThreshold)
			}
			readBit, err := cell.ReadBit()
			if err != nil {
				t.Fatalf("page %d bit %d read: %v", page, bit, err)
			}
			wantBit := (model.bytes[page] >> uint(bit)) & 1
			if !model.markers[page] {
				wantBit = 1
			}
			if readBit != wantBit {
				t.Fatalf("page %d bit %d read=%d want=%d", page, bit, readBit, wantBit)
			}
			if wantProgrammed {
				actual &^= byte(1 << uint(bit))
			}
		}
		if actual != model.bytes[page] {
			t.Fatalf("page %d byte model=0x%02x cells=0x%02x", page, model.bytes[page], actual)
		}
		if db01.Pages[0][page] != hexByte(model.bytes[page]) {
			t.Fatalf("page %d byte model=0x%02x DB01=%s", page, model.bytes[page], db01.Pages[0][page])
		}
		gotRead, err := nandcellblockpageread.Read(block, int64(page), passVoltage)
		if err != nil {
			t.Fatalf("page %d full-pass read: %v", page, err)
		}
		pageBytes, err := device.Read(0, page)
		if err != nil || len(pageBytes) != 1 || gotRead.Byte != pageBytes[0] || gotRead.Byte != model.bytes[page] {
			t.Fatalf("page %d read model=0x%02x adapter=0x%02x DB01=%x err=%v", page, model.bytes[page], gotRead.Byte, pageBytes, err)
		}
		for bit, diagnostic := range gotRead.Strings {
			wantBit := (model.bytes[page] >> uint(bit)) & 1
			if !model.markers[page] {
				wantBit = 1
			}
			if diagnostic.SelectedBit != wantBit || diagnostic.Bit != wantBit || diagnostic.HasPassBlock {
				t.Fatalf("page %d string %d diagnostic=%+v model bit=%d", page, bit, diagnostic, wantBit)
			}
		}
	}
}

func applyHistory(t *testing.T, width int, maximum uint64, history []operation) {
	t.Helper()
	block, device, model := initialState(t, width, maximum)
	assertEntireState(t, block, device, model)
	for index, op := range history {
		beforeBlock, err := block.Inspect()
		if err != nil {
			t.Fatal(err)
		}
		beforeDevice, err := device.Snapshot()
		if err != nil {
			t.Fatal(err)
		}
		priorBlock := block
		mutatedDevice := false
		switch op.kind {
		case readOperation:
			got, gotErr := nandcellblockpageread.Read(block, op.page, passVoltage)
			if op.page < 0 || op.page >= int64(width) {
				if gotErr != nandcellblockpageread.ErrPage || got != (nandwordlinebyte.Observation{}) {
					t.Fatalf("op %d read page %d=(%+v,%v), want zero ErrPage history=%v", index, op.page, got, gotErr, history)
				}
				if _, err := device.Read(0, int(op.page)); err != nandflash.ErrPage {
					t.Fatalf("op %d DB01 read page %d error=%v want ErrPage history=%v", index, op.page, err, history)
				}
			} else {
				if gotErr != nil {
					t.Fatalf("op %d read page %d: %v history=%v", index, op.page, gotErr, history)
				}
				want := model.bytes[op.page]
				if got.Byte != want {
					t.Fatalf("op %d read page %d=0x%02x want 0x%02x history=%v", index, op.page, got.Byte, want, history)
				}
				page, err := device.Read(0, int(op.page))
				if err != nil || len(page) != 1 || page[0] != want {
					t.Fatalf("op %d DB01 read page %d=%x err=%v history=%v", index, op.page, page, err, history)
				}
			}
		case programOperation:
			next, gotErr := nandcellblockpageprogram.Program(block, op.page, op.payload)
			var dbErr error
			if op.page < 0 || op.page >= int64(width) {
				if gotErr != nandcellblockpageprogram.ErrPage {
					t.Fatalf("op %d program page %d error=%v want ErrPage history=%v", index, op.page, gotErr, history)
				}
				dbErr = device.Program(0, int(op.page), []byte{op.payload})
				if dbErr != nandflash.ErrPage {
					t.Fatalf("op %d DB01 program page %d error=%v want ErrPage history=%v", index, op.page, dbErr, history)
				}
			} else if model.markers[op.page] {
				if gotErr != nandwordlineprogram.ErrProgrammed {
					t.Fatalf("op %d program consumed page error=%v want DB03c2 ErrProgrammed history=%v", index, gotErr, history)
				}
				dbErr = device.Program(0, int(op.page), []byte{op.payload})
				if dbErr != nandflash.ErrProgrammed {
					t.Fatalf("op %d DB01 repeat program error=%v want ErrProgrammed history=%v", index, dbErr, history)
				}
			} else {
				if gotErr != nil {
					t.Fatalf("op %d program page %d: %v history=%v", index, op.page, gotErr, history)
				}
				if err := device.Program(0, int(op.page), []byte{op.payload}); err != nil {
					t.Fatalf("op %d DB01 program: %v history=%v", index, err, history)
				}
				block = next
				model.bytes[op.page] = op.payload
				model.markers[op.page] = true
				mutatedDevice = true
			}
		case eraseOperation:
			next, gotErr := block.Erase()
			if model.wear >= model.maximum {
				if gotErr != nandcellblockerase.ErrEraseLimit || !reflect.DeepEqual(next, block) {
					t.Fatalf("op %d erase refusal=(%#v,%v) history=%v", index, next, gotErr, history)
				}
				if err := device.EraseBlock(0); err != nandflash.ErrEraseLimit {
					t.Fatalf("op %d DB01 erase error=%v want ErrEraseLimit history=%v", index, err, history)
				}
			} else {
				if gotErr != nil {
					t.Fatalf("op %d erase: %v history=%v", index, gotErr, history)
				}
				if err := device.EraseBlock(0); err != nil {
					t.Fatalf("op %d DB01 erase: %v history=%v", index, err, history)
				}
				block = next
				model.wear++
				for page := range model.bytes {
					model.bytes[page] = 0xff
					model.markers[page] = false
				}
				mutatedDevice = true
			}
		default:
			t.Fatalf("unknown operation in history %v", history)
		}

		priorAgain, err := priorBlock.Inspect()
		if err != nil || !reflect.DeepEqual(priorAgain, beforeBlock) {
			t.Fatalf("op %d changed prior block snapshot, history=%v", index, history)
		}
		if !mutatedDevice {
			afterDevice, err := device.Snapshot()
			if err != nil || !reflect.DeepEqual(afterDevice, beforeDevice) {
				t.Fatalf("op %d read/refusal changed DB01 snapshot, history=%v", index, history)
			}
		}
		assertEntireState(t, block, device, model)
	}
}

func enumerateAll(t *testing.T, maximum uint64, history []operation, count *int) {
	t.Helper()
	applyHistory(t, 2, maximum, history)
	*count++
	if len(history) == 4 {
		return
	}
	alphabet := []operation{
		{kind: readOperation, page: -1},
		{kind: readOperation, page: 0},
		{kind: readOperation, page: 1},
		{kind: readOperation, page: 2},
		{kind: programOperation, page: 0, payload: 0x00},
		{kind: programOperation, page: 0, payload: 0xff},
		{kind: programOperation, page: 1, payload: 0x5a},
		{kind: programOperation, page: 2, payload: 0xa5},
		{kind: eraseOperation},
	}
	for _, op := range alphabet {
		next := append(append([]operation(nil), history...), op)
		enumerateAll(t, maximum, next, count)
	}
}

func TestBoundedHistoryEnumeration(t *testing.T) {
	count := 0
	for maximum := uint64(0); maximum <= 2; maximum++ {
		enumerateAll(t, maximum, nil, &count)
	}
	if count != 22143 {
		t.Fatalf("enumerated %d histories, want 22143", count)
	}
}

func TestLongerReorderedHistoryAndConsumedAllOnesMarker(t *testing.T) {
	history := []operation{
		{kind: programOperation, page: 0, payload: 0xff},
		{kind: readOperation, page: 0},
		{kind: programOperation, page: 0, payload: 0x00},
		{kind: programOperation, page: 1, payload: 0x5a},
		{kind: eraseOperation},
		{kind: programOperation, page: 0, payload: 0x81},
		{kind: readOperation, page: 1},
		{kind: eraseOperation},
		{kind: eraseOperation},
	}
	applyHistory(t, 2, 2, history)
}

func hexByte(value byte) string {
	const digits = "0123456789abcdef"
	return string([]byte{digits[value>>4], digits[value&0x0f]})
}
