package ftlmetadatadevice

import (
	"bytes"
	"math/rand"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestEraseDataBlockProtectsCommittedMetadataBeforeRawErase(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1})
	device := newMetadataDevice(t, 1, 6, 2)
	record := ftlmappingrecordRecordForEraseTest()
	device, receipt, err := ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, record, completeProgramCut())
	if err != nil || receipt != (ftlnandrelocation.UnownedProgramReceipt{Physical: 2, Programmed: true, Acknowledged: true}) {
		t.Fatalf("seed committed metadata receipt=%+v err=%v", receipt, err)
	}
	before := device.Snapshot()
	if before.Pages[2].Bytes[ftlmappingrecordFrameSizeForEraseTest()] == 0xff || !before.Pages[2].Programmed {
		t.Fatalf("metadata page did not contain a committed frame: %+v", before.Pages[2])
	}

	// The raw media operation is intentionally still usable by the later
	// metadata compactor, while the ordinary data-reclamation wrapper fences it.
	raw, rawReceipt, rawErr := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if rawErr != nil || rawReceipt != (ftlnandrelocation.EraseReceipt{Block: 1, Released: true, Acknowledged: true}) {
		t.Fatalf("raw metadata erase receipt=%+v err=%v", rawReceipt, rawErr)
	}
	rawSnapshot := raw.Snapshot()
	if rawSnapshot.Pages[2].Programmed || !bytes.Equal(rawSnapshot.Pages[2].Bytes, erasedMetadataPayload()) ||
		rawSnapshot.Pages[3].Programmed || !bytes.Equal(rawSnapshot.Pages[3].Bytes, erasedMetadataPayload()) ||
		raw.ReclamationSnapshot().Blocks[1].CompletedErases != 1 {
		t.Fatal("raw completed erase did not release committed metadata media")
	}

	for _, cut := range []ftlnandrelocation.EraseCut{
		{Kind: nandblockerasecuts.Complete},
		{Kind: nandblockerasecuts.CutKind(255)},
	} {
		next, guardedReceipt, guardedErr := EraseDataBlock(device, layout, ledger, 1, cut)
		if guardedErr != ErrDataReclamationBlockExcluded || guardedReceipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
			t.Fatalf("metadata exclusion must precede raw checks: cut=%+v receipt=%+v err=%v", cut, guardedReceipt, guardedErr)
		}
	}
	if !sameSnapshot(device.Snapshot(), before) {
		t.Fatal("guarded refusal changed its predecessor")
	}

	// Even a raw device that has a live owner in the reserved extent is
	// stopped at the metadata fence, before the lower occupancy refusal.
	occupied := newMetadataDevice(t, 1, 6, 2)
	occupied = programUnownedForEraseTest(t, occupied, 0, 0)
	occupied = programUnownedForEraseTest(t, occupied, 0, 1)
	occupied, _, err = occupied.Write(0, erasedMetadataPayload(), completeCut())
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := occupied.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete}); err != ftlnandrelocation.ErrIneligibleBlock {
		t.Fatalf("raw live-owner erase error=%v", err)
	}
	occupiedBefore := occupied.Snapshot()
	guarded, guardedReceipt, guardedErr := EraseDataBlock(occupied, layout, ledger, 1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if guardedErr != ErrDataReclamationBlockExcluded || guardedReceipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(guarded.Snapshot(), occupiedBefore) {
		t.Fatalf("metadata fence must precede live-owner refusal: receipt=%+v err=%v", guardedReceipt, guardedErr)
	}
}

func TestEraseDataBlockPrecedenceAndAllExcludedStatuses(t *testing.T) {
	layout, available, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	device := newMetadataDevice(t, 1, 6, 2)
	var noLayout ftlmetadatalayout.Layout
	var noLedger ftlallocationretirement.Ledger
	wrongGeometry := newMetadataDevice(t, 1, 8, 2)
	for _, test := range []struct {
		name   string
		device ftlnandrelocation.Device
		layout ftlmetadatalayout.Layout
		ledger ftlallocationretirement.Ledger
		block  int64
		cut    ftlnandrelocation.EraseCut
		want   error
	}{
		{"layout before signed block", device, noLayout, noLedger, -1, ftlnandrelocation.EraseCut{Kind: 255}, ftlmetadatalayout.ErrUnconfigured},
		{"ledger before signed block", device, layout, noLedger, -1, ftlnandrelocation.EraseCut{Kind: 255}, ftlallocationretirement.ErrUnconfigured},
		{"geometry before signed block", wrongGeometry, layout, available, -1, ftlnandrelocation.EraseCut{Kind: 255}, ErrGeometryMismatch},
		{"negative signed block", device, layout, available, -1, ftlnandrelocation.EraseCut{Kind: 255}, ftlnandrelocation.ErrInvalidBlockIndex},
		{"large signed block", device, layout, available, int64(^uint64(0) >> 1), ftlnandrelocation.EraseCut{Kind: 255}, ftlnandrelocation.ErrInvalidBlockIndex},
		{"metadata block precedes invalid cut", device, layout, available, 1, ftlnandrelocation.EraseCut{Kind: 255}, ErrDataReclamationBlockExcluded},
	} {
		t.Run(test.name, func(t *testing.T) {
			before := test.device.Snapshot()
			next, receipt, err := EraseDataBlock(test.device, test.layout, test.ledger, test.block, test.cut)
			if err != test.want || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
				t.Fatalf("receipt=%+v err=%v want %v", receipt, err, test.want)
			}
		})
	}

	factory, err := ftlallocationretirement.New(6, 2, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	draining, err := available.BeginRetirement(2)
	if err != nil {
		t.Fatal(err)
	}
	retired, err := draining.CompleteRetirement(2, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	for name, ledger := range map[string]ftlallocationretirement.Ledger{
		"factory bad": factory,
		"draining":    draining,
		"retired":     retired,
	} {
		t.Run(name, func(t *testing.T) {
			before := device.Snapshot()
			next, receipt, gotErr := EraseDataBlock(device, layout, ledger, 2, ftlnandrelocation.EraseCut{Kind: 255})
			if gotErr != ErrDataReclamationBlockExcluded || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
				t.Fatalf("excluded %s block receipt=%+v err=%v", name, receipt, gotErr)
			}
		})
	}
}

func TestEraseDataBlockComparesEveryCutWithRawErase(t *testing.T) {
	layout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	cuts := []ftlnandrelocation.EraseCut{
		{Kind: nandblockerasecuts.BeforeAccept},
		{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0},
		{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1},
		{Kind: nandblockerasecuts.AfterMedia},
		{Kind: nandblockerasecuts.Complete},
	}
	checked := 0
	for pattern := byte(0); pattern < 3; pattern++ {
		for _, cut := range cuts {
			device := newMetadataDevice(t, 1, 6, 2)
			if pattern == 0 || pattern == 2 {
				device = programUnownedForEraseTest(t, device, 0, 0)
			}
			if pattern == 1 {
				var err error
				device, _, err = device.Write(0, erasedMetadataPayload(), completeCut())
				if err != nil {
					t.Fatal(err)
				}
			}
			if pattern == 2 {
				var err error
				device, _, err = device.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
				if err != nil {
					t.Fatal(err)
				}
			}
			before := device.Snapshot()
			want, wantReceipt, wantErr := device.EraseBlock(0, cut)
			got, gotReceipt, gotErr := EraseDataBlock(device, layout, ledger, 0, cut)
			if gotErr != wantErr || gotReceipt != wantReceipt || !sameSnapshot(got.Snapshot(), want.Snapshot()) {
				t.Fatalf("pattern=%d cut=%+v got=%+v/%v want=%+v/%v", pattern, cut, gotReceipt, gotErr, wantReceipt, wantErr)
			}
			if !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("pattern=%d cut=%+v mutated predecessor", pattern, cut)
			}
			checked++
		}
	}
	if checked != 15 {
		t.Fatalf("cut parity checks=%d, want 15", checked)
	}
}

func TestEraseDataBlockForwardsActiveIncompleteAndBudgetResults(t *testing.T) {
	layout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	device := newMetadataDevice(t, 1, 6, 2)
	device, _, err := device.Write(0, erasedMetadataPayload(), completeCut())
	if err != nil {
		t.Fatal(err)
	}
	device = programUnownedForEraseTest(t, device, 0, 1)
	active, err := device.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	beforeActive := active.Snapshot()
	got, receipt, gotErr := EraseDataBlock(active, layout, ledger, 0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if gotErr != ftlnandrelocation.ErrEvacuationActive || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), beforeActive) {
		t.Fatalf("active erase result=%+v/%v", receipt, gotErr)
	}

	partialDevice := programUnownedForEraseTest(t, newMetadataDevice(t, 1, 6, 2), 0, 0)
	partial, partialReceipt, err := EraseDataBlock(partialDevice, layout, ledger, 0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
	if err != nil || partialReceipt != (ftlnandrelocation.EraseReceipt{Block: 0}) || !partial.ReclamationSnapshot().Blocks[0].IncompleteErase {
		t.Fatalf("partial data erase=%+v/%v", partialReceipt, err)
	}
	resumed, resumedReceipt, err := EraseDataBlock(partial, layout, ledger, 0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil || resumedReceipt != (ftlnandrelocation.EraseReceipt{Block: 0, Released: true, Acknowledged: true}) || resumed.ReclamationSnapshot().Blocks[0].CompletedErases != 1 {
		t.Fatalf("resume data erase=%+v/%v", resumedReceipt, err)
	}
	if !partial.ReclamationSnapshot().Blocks[0].IncompleteErase {
		t.Fatal("resuming mutated the retained partial predecessor")
	}

	limited := newMetadataDevice(t, 1, 6, 2)
	for generation := 0; generation < 4; generation++ {
		limited = programUnownedForEraseTest(t, limited, 0, 0)
		limited, _, err = limited.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		if err != nil {
			t.Fatalf("setup generation %d: %v", generation, err)
		}
	}
	limited = programUnownedForEraseTest(t, limited, 0, 0)
	beforeLimited := limited.Snapshot()
	rawLimited, rawReceipt, rawErr := limited.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if rawErr != nandblockerasecuts.ErrEraseLimit || rawReceipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(rawLimited.Snapshot(), beforeLimited) {
		t.Fatalf("raw exhausted erase=%+v/%v", rawReceipt, rawErr)
	}
	got, receipt, gotErr = EraseDataBlock(limited, layout, ledger, 0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if gotErr != rawErr || receipt != rawReceipt || !sameSnapshot(got.Snapshot(), beforeLimited) {
		t.Fatalf("allowed exhausted erase=%+v/%v want %+v/%v", receipt, gotErr, rawReceipt, rawErr)
	}
}

func TestSeededEraseDataBlockRawParity(t *testing.T) {
	layout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	random := rand.New(rand.NewSource(0xDB05E2B2E1))
	checked, successful, refused := 0, 0, 0
	for history := 0; history < 128; history++ {
		device := newMetadataDevice(t, 1, 6, 2)
		seedBlock := int64(history%2) * 2
		device = programUnownedForEraseTest(t, device, seedBlock, int64(history%2))
		for step := 0; step < 8; step++ {
			command := byte(random.Intn(256))
			block := int64(command>>2) % 3
			cut := eraseCutFromByte(command)
			before := device.Snapshot()
			got, gotReceipt, gotErr := EraseDataBlock(device, layout, ledger, block, cut)
			if block == 1 {
				if gotErr != ErrDataReclamationBlockExcluded || gotReceipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
					t.Fatalf("seed history=%d step=%d protected block result=%+v/%v", history, step, gotReceipt, gotErr)
				}
			} else {
				want, wantReceipt, wantErr := device.EraseBlock(block, cut)
				if gotErr != wantErr || gotReceipt != wantReceipt || !sameSnapshot(got.Snapshot(), want.Snapshot()) {
					t.Fatalf("seed history=%d step=%d block=%d cut=%+v got=%+v/%v want=%+v/%v", history, step, block, cut, gotReceipt, gotErr, wantReceipt, wantErr)
				}
			}
			if !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("seed refusal or transition mutated predecessor")
			}
			if gotErr == nil {
				successful++
				device = got
			} else {
				refused++
			}
			checked++
		}
	}
	if checked != 1024 || successful == 0 || refused == 0 {
		t.Fatalf("seeded parity counts=%d success=%d refused=%d", checked, successful, refused)
	}
	t.Logf("seed 0xDB05E2B2E1: %d parity steps, %d accepted, %d refused", checked, successful, refused)
}

func FuzzEraseDataBlockRawParity(f *testing.F) {
	for _, commands := range [][]byte{{0, 1, 4, 8, 13}, {3, 7, 11, 15, 19, 23}, {1, 1, 1, 2, 4, 8, 16}} {
		f.Add(commands)
	}
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 96 {
			return
		}
		layout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
		device := newMetadataDevice(t, 1, 6, 2)
		device = programUnownedForEraseTest(t, device, 0, 0)
		device = programUnownedForEraseTest(t, device, 2, 1)
		for index, command := range commands {
			block := int64(command>>2) % 3
			cut := eraseCutFromByte(command)
			before := device.Snapshot()
			got, gotReceipt, gotErr := EraseDataBlock(device, layout, ledger, block, cut)
			if block == 1 {
				if gotErr != ErrDataReclamationBlockExcluded || gotReceipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
					t.Fatalf("command %d protected block result=%+v/%v", index, gotReceipt, gotErr)
				}
			} else {
				want, wantReceipt, wantErr := device.EraseBlock(block, cut)
				if gotErr != wantErr || gotReceipt != wantReceipt || !sameSnapshot(got.Snapshot(), want.Snapshot()) {
					t.Fatalf("command %d block=%d cut=%+v got=%+v/%v want=%+v/%v", index, block, cut, gotReceipt, gotErr, wantReceipt, wantErr)
				}
			}
			if !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("command %d mutated predecessor", index)
			}
			if gotErr == nil {
				device = got
			}
		}
	})
}

func programUnownedForEraseTest(t *testing.T, device ftlnandrelocation.Device, block, page int64) ftlnandrelocation.Device {
	t.Helper()
	next, receipt, err := device.ProgramUnownedPage(block, page, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || receipt != (ftlnandrelocation.UnownedProgramReceipt{Physical: block*2 + page, Programmed: true, Acknowledged: true}) {
		t.Fatalf("seed unowned page (%d,%d) receipt=%+v err=%v", block, page, receipt, err)
	}
	return next
}

func eraseCutFromByte(value byte) ftlnandrelocation.EraseCut {
	switch value % 5 {
	case 0:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.BeforeAccept}
	case 1:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0}
	case 2:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1}
	case 3:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia}
	default:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete}
	}
}

func ftlmappingrecordRecordForEraseTest() ftlmappingrecord.Record {
	return ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 4, Physical: 0, CompletedErases: 0}
}

func completeProgramCut() ftlnandrelocation.Cut {
	return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
}

func ftlmappingrecordFrameSizeForEraseTest() int {
	return metadataRecordPageSize - 1
}
