package ftlmetadatadevice

import (
	"errors"
	"math/rand"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestProgramEraseIntentSlotEveryCutMatchesIndependentPageModel(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 31, Block: 1, CompletedErases: 17, Stale: []bool{true, false}}
	payload, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(intent)
	if err != nil {
		t.Fatal(err)
	}
	cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
	for prefix := 0; prefix <= ftleraseintentrecord.FrameSize; prefix++ {
		// Prefixes stop before the final commit marker of the 53-byte slot.
		cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
	}
	cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if len(payload) != ftleraseintentrecord.FrameSize+1 || len(cuts) != 56 {
		t.Fatalf("slot/cut width=%d/%d, want 53/56", len(payload), len(cuts))
	}
	for index, cut := range cuts {
		device := newMetadataDevice(t, 1, 4, 2)
		before := device.Snapshot()
		wantSnapshot, wantReceipt, wantState := modelMetadataProgram(before, 2, payload[:], nandpageprogramcuts.Cut(cut))
		got, receipt, callErr := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut(cut))
		if callErr != nil || receipt != wantReceipt || !sameSnapshot(got.Snapshot(), wantSnapshot) {
			t.Fatalf("cut[%d]=%+v receipt=%+v err=%v want receipt=%+v", index, cut, receipt, callErr, wantReceipt)
		}
		if !sameSnapshot(device.Snapshot(), before) {
			t.Fatalf("cut[%d]=%+v mutated predecessor", index, cut)
		}
		blockEvidence, observeErr := got.ObserveBlock(1)
		if observeErr != nil {
			t.Fatalf("cut[%d]=%+v block observation: %v", index, cut, observeErr)
		}
		read, readErr := ftlmetadatarecordreader.ObserveSlot(blockEvidence, profile, 1, 0)
		observation := read.Slot
		if readErr != nil || observation.State != wantState {
			t.Fatalf("cut[%d]=%+v mixed read=%+v/%v want state=%v", index, cut, read, readErr, wantState)
		}
		if read.Block != 1 || read.Page != 0 || read.CompletedErases != 0 {
			t.Fatalf("cut[%d] physical coordinates/generation=%+v", index, read)
		}
		if wantState == ftlmappingrecordpage.Committed {
			if observation.Family != ftlmetadatarecordslot.EraseIntent || observation.EraseIntent.Sequence != intent.Sequence || observation.EraseIntent.Block != intent.Block || observation.EraseIntent.CompletedErases != intent.CompletedErases || !boolsEqual(observation.EraseIntent.Stale, intent.Stale) {
				t.Fatalf("cut[%d]=%+v mixed FTLE readback=%+v", index, cut, observation)
			}
		} else if observation.Family != ftlmetadatarecordslot.NoRecord {
			t.Fatalf("cut[%d]=%+v exposed family before marker: %+v", index, cut, observation)
		}
		if cut.Kind == nandpageprogramcuts.AfterMedia && (!receipt.Programmed || receipt.Acknowledged || wantState != ftlmappingrecordpage.Committed) {
			t.Fatalf("AfterMedia acknowledgment/state=%+v/%v", receipt, wantState)
		}
	}
}

func TestProgramEraseIntentSlotFullFramePrefixRemainsSpent(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 31, Block: 1, CompletedErases: 17, Stale: []bool{true, false}}
	got, receipt, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: ftleraseintentrecord.FrameSize})
	if err != nil {
		t.Fatal(err)
	}
	page := got.Snapshot().Pages[2]
	block, err := got.ObserveBlock(1)
	if err != nil {
		t.Fatal(err)
	}
	read, err := ftlmetadatarecordreader.ObserveSlot(block, profile, 1, 0)
	if !receipt.Programmed || receipt.Acknowledged || page.Bytes[len(page.Bytes)-1] != 0xff || err != nil || read.Slot.State != ftlmappingrecordpage.Spent || read.Slot.Family != ftlmetadatarecordslot.NoRecord {
		t.Fatalf("full-frame prefix became visible: receipt=%+v state=%v marker=%02x read=%+v err=%v", receipt, read.Slot.State, page.Bytes[len(page.Bytes)-1], read, err)
	}
}

func TestProgramEraseIntentSlotPrecedenceAndAtomicRefusals(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	valid := ftleraseroleevidence.RetainedIntent{Sequence: 9, Block: 1, Stale: []bool{true, false}}
	invalid := ftleraseroleevidence.RetainedIntent{Block: -1, Stale: []bool{false, false}}
	badBlock := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: -1, Stale: []bool{true, false}}
	badGeneration := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 1, CompletedErases: ftleraseintentrecord.MaxCompletedErases + 1, Stale: []bool{true, false}}
	noStale := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 1, Stale: []bool{false, false}}
	badWidth := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 1, Stale: nil}
	unavailable, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	wrongDevice := newMetadataDevice(t, 1, 6, 2)
	wrongProfile, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	var zeroLayout ftlmetadatalayout.Layout
	var zeroLedger ftlallocationretirement.Ledger
	invalidCut := ftlnandrelocation.Cut{Kind: nandpageprogramcuts.CutKind(255)}
	cases := []struct {
		name        string
		dev         ftlnandrelocation.Device
		lay         ftlmetadatalayout.Layout
		led         ftlallocationretirement.Ledger
		prof        nandinservicereadfaults.Profile
		block, page int64
		intent      ftleraseroleevidence.RetainedIntent
		cut         ftlnandrelocation.Cut
		want        error
	}{
		{"composition", device, zeroLayout, zeroLedger, profile, -1, -1, invalid, invalidCut, ftlmetadatalayout.ErrUnconfigured},
		{"ledger", device, layout, zeroLedger, profile, -1, -1, invalid, invalidCut, ftlallocationretirement.ErrUnconfigured},
		{"device geometry", wrongDevice, layout, ledger, profile, -1, -1, invalid, invalidCut, ErrGeometryMismatch},
		{"profile geometry", device, layout, ledger, wrongProfile, -1, -1, invalid, invalidCut, ErrFaultProfileGeometryMismatch},
		{"negative block", device, layout, ledger, profile, -1, 0, invalid, invalidCut, nandinservicereadfaults.ErrBlock},
		{"large block", device, layout, ledger, profile, 2, 0, invalid, invalidCut, nandinservicereadfaults.ErrBlock},
		{"negative page", device, layout, ledger, profile, 1, -1, invalid, invalidCut, nandinservicereadfaults.ErrPage},
		{"large page", device, layout, ledger, profile, 1, 2, invalid, invalidCut, nandinservicereadfaults.ErrPage},
		{"reservation", device, layout, ledger, profile, 0, 0, invalid, invalidCut, ErrNotMetadataBlock},
		{"readability", device, layout, ledger, unavailable, 1, 0, invalid, invalidCut, nandinservicereadfaults.ErrBlockUnavailable},
		{"encoding before cut", device, layout, ledger, profile, 1, 0, invalid, invalidCut, ftleraseintentrecord.ErrSequence},
		{"record block before cut", device, layout, ledger, profile, 1, 0, badBlock, invalidCut, ftleraseintentrecord.ErrBlock},
		{"record generation before cut", device, layout, ledger, profile, 1, 0, badGeneration, invalidCut, ftleraseintentrecord.ErrGeneration},
		{"empty stale before cut", device, layout, ledger, profile, 1, 0, noStale, invalidCut, ftleraseintentrecord.ErrNoStalePages},
		{"wrong width before cut", device, layout, ledger, profile, 1, 0, badWidth, invalidCut, ftleraseintentrecord.ErrPageCount},
		{"program cut", device, layout, ledger, profile, 1, 0, valid, invalidCut, nandpageprogramcuts.ErrInvalidCut},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			before := tc.dev.Snapshot()
			got, receipt, gotErr := ProgramEraseIntentSlot(tc.dev, tc.lay, tc.led, tc.prof, tc.block, tc.page, tc.intent, tc.cut)
			if !errors.Is(gotErr, tc.want) || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) || !sameSnapshot(tc.dev.Snapshot(), before) {
				t.Fatalf("refusal precedence got=%v receipt=%+v", gotErr, receipt)
			}
		})
	}
}

func TestProgramEraseIntentSlotCompositionGuardPrecedesEncoding(t *testing.T) {
	device := newMetadataDevice(t, 1, 4, 2)
	_, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	var unconfigured ftlmetadatalayout.Layout
	invalid := ftleraseroleevidence.RetainedIntent{}
	before := device.Snapshot()
	got, receipt, err := ProgramEraseIntentSlot(device, unconfigured, ledger, profile, 1, 0, invalid, ftlnandrelocation.Cut{})
	if !errors.Is(err, ftlmetadatalayout.ErrUnconfigured) || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("composition guard must precede erase-intent encoding: receipt=%+v err=%v", receipt, err)
	}
}

func TestProgramEraseIntentSlotPreservesMappingsAndOtherBlocks(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	payload := erasedMetadataPayload()
	payload[0], payload[1] = 0x61, 0x62
	device, _, err := device.Write(0, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 22, Block: 1, Stale: []bool{true, false}}
	next, _, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	after := next.Snapshot()
	if !sameSnapshot(device.Snapshot(), before) || before.Map.LogicalToPhysical[0] != after.Map.LogicalToPhysical[0] || !bytesEqual(before.Pages[0].Bytes, after.Pages[0].Bytes) || before.Map.PhysicalStatus[0] != after.Map.PhysicalStatus[0] {
		t.Fatal("programming the intent changed its predecessor or a data owner")
	}
}

func TestProgramEraseIntentSlotReservedOwnerPrecedesReadAndEncoding(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1, 2})
	device := newMetadataDevice(t, 3, 6, 2)
	for logical := int64(0); logical < 3; logical++ {
		var writeErr error
		device, _, writeErr = device.Write(logical, erasedMetadataPayload(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if writeErr != nil {
			t.Fatal(writeErr)
		}
	}
	unavailable, err := profile.MarkUnavailable(2)
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	got, receipt, gotErr := ProgramEraseIntentSlot(device, layout, ledger, unavailable, 2, 0, ftleraseroleevidence.RetainedIntent{}, ftlnandrelocation.Cut{Kind: 255})
	var owner MetadataBlockHasOwners
	if !errors.As(gotErr, &owner) || owner.Block != 1 || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("later reserved owner did not precede read/encode: owner=%+v receipt=%+v err=%v", owner, receipt, gotErr)
	}
}

func TestProgramEraseIntentSlotConsumedAndIncompleteTargetPrecedeCut(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 1, Stale: []bool{true, false}}
	spent, _, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil {
		t.Fatal(err)
	}
	before := spent.Snapshot()
	got, receipt, err := ProgramEraseIntentSlot(spent, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut{Kind: 255})
	if !errors.Is(err, ftlpagemap.ErrPhysicalPageUnavailable) || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("consumed page must precede malformed cut: receipt=%+v err=%v", receipt, err)
	}
	programmed, _, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	partial, _, err := programmed.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	before = partial.Snapshot()
	got, receipt, err = ProgramEraseIntentSlot(partial, layout, ledger, profile, 1, 1, intent, ftlnandrelocation.Cut{Kind: 255})
	if !errors.Is(err, ftlnandrelocation.ErrEvacuationBlockIncomplete) || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("incomplete block must precede malformed cut: receipt=%+v err=%v", receipt, err)
	}
}

func TestSeededProgramEraseIntentSlotHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0x05e3b3c2))
	for step := 0; step < 5000; step++ {
		layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
		device := newMetadataDevice(t, 1, 4, 2)
		stale := []bool{rng.Intn(2) == 0, true}
		intent := ftleraseroleevidence.RetainedIntent{Sequence: uint64(step + 1), Block: 1, CompletedErases: 0, Stale: stale}
		cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.CutKind(rng.Intn(4))}
		if cut.Kind == nandpageprogramcuts.AfterPrefix {
			cut.PrefixBytes = rng.Intn(ftleraseintentrecord.FrameSize + 1)
		}
		wantPayload, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(intent)
		if err != nil {
			t.Fatal(err)
		}
		want, wantReceipt, _ := modelMetadataProgram(device.Snapshot(), 2, wantPayload[:], cut)
		got, receipt, gotErr := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut(cut))
		if gotErr != nil || receipt != wantReceipt || !sameSnapshot(got.Snapshot(), want) {
			t.Fatalf("seeded step %d cut=%+v receipt=%+v err=%v", step, cut, receipt, gotErr)
		}
	}
}

func FuzzProgramEraseIntentSlot(f *testing.F) {
	for _, seed := range [][]byte{{0}, {1, 0}, {52, 1}, {53, 3, 0xff}, {255, 2, 0xaa, 0x55}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 128 {
			t.Skip()
		}
		layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
		device := newMetadataDevice(t, 1, 4, 2)
		stale := []bool{true, false}
		intent := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 1, Stale: stale}
		if len(input) > 0 && input[0]&1 != 0 {
			intent.Sequence = 0
		}
		if len(input) > 1 && input[1]&1 != 0 {
			intent.Block = -1
		}
		cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}
		if len(input) > 2 {
			switch input[2] % 5 {
			case 0:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept}
			case 1:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: int(input[0]) % (ftleraseintentrecord.FrameSize + 1)}
			case 2:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}
			case 3:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}
			default:
				cut = nandpageprogramcuts.Cut{Kind: 255}
			}
		}
		before := device.Snapshot()
		wantPayload, encodeErr := ftlmetadatarecordslot.EncodeEraseIntentSlot(intent)
		got, receipt, gotErr := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut(cut))
		if encodeErr != nil {
			if !errors.Is(gotErr, encodeErr) || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("encoded refusal mismatch: %v", gotErr)
			}
			return
		}
		want, wantReceipt, _ := modelMetadataProgram(before, 2, wantPayload[:], cut)
		var wantErr error
		if _, applyErr := nandpageprogramcuts.Apply(ftleraseintentrecord.FrameSize+1, nandpageprogramcuts.PageState{Bytes: erasedMetadataPayload()}, wantPayload[:], nandpageprogramcuts.Cut(cut)); applyErr != nil {
			wantErr = applyErr
		}
		if wantErr != nil {
			if !errors.Is(gotErr, wantErr) || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("lower refusal mismatch: got %v want %v", gotErr, wantErr)
			}
			return
		}
		if gotErr != nil || receipt != wantReceipt || !sameSnapshot(got.Snapshot(), want) {
			t.Fatalf("runtime mismatch: receipt=%+v err=%v", receipt, gotErr)
		}
	})
}

func boolsEqual(left, right []bool) bool {
	if len(left) != len(right) {
		return false
	}
	for i := range left {
		if left[i] != right[i] {
			return false
		}
	}
	return true
}

func bytesEqual(left, right []byte) bool {
	if len(left) != len(right) {
		return false
	}
	for i := range left {
		if left[i] != right[i] {
			return false
		}
	}
	return true
}
