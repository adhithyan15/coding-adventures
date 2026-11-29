package ftlmetadatadevice

import (
	"bytes"
	"reflect"
	"strconv"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestStartDataEraseWithIntentMatchesRawEraseForEachCut(t *testing.T) {
	cuts := []ftlnandrelocation.EraseCut{
		{Kind: nandblockerasecuts.BeforeAccept},
		{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0},
		{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1},
		{Kind: nandblockerasecuts.AfterMedia},
		{Kind: nandblockerasecuts.Complete},
	}
	for _, cut := range cuts {
		t.Run(eraseCutName(cut), func(t *testing.T) {
			device, layout, ledger, profile, accepted := seedCapturedIntent(t, 29, []int64{0})
			before := device.Snapshot()
			maskBefore := append([]bool(nil), accepted[0].Slot.EraseIntent.Stale...)
			got, gotReceipt, gotErr := StartDataEraseWithIntent(device, layout, ledger, profile, accepted, 0, 29, cut)
			if gotErr != nil {
				t.Fatalf("cut=%+v refusal=%v", cut, gotErr)
			}
			assertStartEraseCutModel(t, before, got.Snapshot(), got.ReclamationSnapshot().Blocks[0], gotReceipt, cut)
			if gotReceipt.Block != 0 {
				t.Fatalf("cut=%+v receipt block=%d", cut, gotReceipt.Block)
			}
			if !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("cut=%+v mutated retained predecessor", cut)
			}
			if !reflect.DeepEqual(accepted[0].Slot.EraseIntent.Stale, maskBefore) {
				t.Fatalf("cut=%+v mutated retained accepted mask", cut)
			}
		})
	}
}

func TestStartDataEraseWithIntentRejectsFreshCaptureDrift(t *testing.T) {
	device, layout, ledger, profile, accepted := seedCapturedIntent(t, 37, []int64{0})
	device = programUnownedIntentPageForTest(t, device, 0, 1)
	before := device.Snapshot()
	got, receipt, err := StartDataEraseWithIntent(device, layout, ledger, profile, accepted, 0, 37, completeEraseCut())
	if err != ftlprotectederaseintent.ErrStaleMaskMismatch || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("fresh capture drift got=%+v/%v want stale-mask mismatch and unchanged device", receipt, err)
	}
}

func TestStartDataEraseWithIntentRejectsAmbiguousAdmittedWindowBeforeReread(t *testing.T) {
	device, layout, ledger, profile, accepted := seedCapturedIntent(t, 41, []int64{0})
	intent, err := device.CaptureEraseIntent(0, 42)
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 1, intent, completeProgramCut())
	if err != nil {
		t.Fatal(err)
	}
	second, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 1)
	if err != nil {
		t.Fatal(err)
	}
	accepted = append(accepted, second)
	unavailable, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	got, receipt, gotErr := StartDataEraseWithIntent(device, layout, ledger, unavailable, accepted, 0, 41, completeEraseCut())
	if gotErr != ftleraseintentselector.ErrAmbiguousIntent || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("ambiguous window got=%+v/%v, want selector ambiguity before read fault", receipt, gotErr)
	}
}

func TestStartDataEraseWithIntentDetectsReplacedMetadataGeneration(t *testing.T) {
	device, layout, ledger, profile, accepted := seedCapturedIntent(t, 43, []int64{0})
	intent, err := device.CaptureEraseIntent(0, 43)
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(1, completeEraseCut())
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, completeProgramCut())
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	got, receipt, gotErr := StartDataEraseWithIntent(device, layout, ledger, profile, accepted, 0, 43, completeEraseCut())
	if gotErr != ErrIntentMetadataGenerationMismatch || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("replaced metadata got=%+v/%v, want metadata-generation refusal", receipt, gotErr)
	}
}

func TestStartDataEraseWithIntentPreservesPolicyAndReadPrecedence(t *testing.T) {
	device, layout, ledger, profile, accepted := seedCapturedIntent(t, 47, []int64{0})
	before := device.Snapshot()
	wrongGeometry := newIntentDeviceWithPhysical(t, 8)
	// The configured metadata layout excludes block 1; policy still wins over
	// a missing authority, invalid sequence and malformed lower erase cut.
	for _, tc := range []struct {
		name     string
		device   ftlnandrelocation.Device
		layout   ftlmetadatalayout.Layout
		block    int64
		sequence uint64
		accepted []ftlmetadatarecordreader.Observation
		want     error
	}{
		{"excluded before capture", device, layout, 1, 0, nil, ErrDataReclamationBlockExcluded},
		{"geometry before target", wrongGeometry, layout, -1, 0, nil, ErrGeometryMismatch},
		{"missing authority before read", device, layout, 0, 47, nil, ftleraseintentselector.ErrMissingIntent},
		{"capture sequence before selector", device, layout, 0, 0, accepted, ftlnandrelocation.ErrInvalidEraseIntentSequence},
	} {
		t.Run(tc.name, func(t *testing.T) {
			caseBefore := tc.device.Snapshot()
			got, receipt, err := StartDataEraseWithIntent(tc.device, tc.layout, ledger, profile, tc.accepted, tc.block, tc.sequence, ftlnandrelocation.EraseCut{Kind: 255})
			if err != tc.want || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), caseBefore) {
				t.Fatalf("got=%+v/%v want error %v with unchanged device", receipt, err, tc.want)
			}
		})
	}

	unavailable, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	got, receipt, err := StartDataEraseWithIntent(device, layout, ledger, unavailable, accepted, 0, 47, completeEraseCut())
	if err != nandinservicereadfaults.ErrBlockUnavailable || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("selected unreadable slot got=%+v/%v, want lower read refusal", receipt, err)
	}
}

func TestStartDataEraseWithIntentPreservesCaptureRefusals(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1})
	for _, tc := range []struct {
		name   string
		device ftlnandrelocation.Device
		want   error
	}{
		{"no stale pages", newIntentDevice(t), ftlnandrelocation.ErrIneligibleBlock},
	} {
		t.Run(tc.name, func(t *testing.T) {
			before := tc.device.Snapshot()
			got, receipt, err := StartDataEraseWithIntent(tc.device, layout, ledger, profile, nil, 0, 71, completeEraseCut())
			if err != tc.want || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("capture refusal got=%+v/%v want %v", receipt, err, tc.want)
			}
		})
	}

	partial := programUnownedIntentPageForTest(t, newIntentDevice(t), 0, 0)
	partial, _, err := partial.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
	if err != nil {
		t.Fatal(err)
	}
	before := partial.Snapshot()
	got, receipt, err := StartDataEraseWithIntent(partial, layout, ledger, profile, nil, 0, 72, completeEraseCut())
	if err != ftlnandrelocation.ErrEraseIntentBlockIncomplete || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("incomplete capture got=%+v/%v", receipt, err)
	}

	limited, err := ftlnandrelocation.NewWithEraseBlocks(1, 6, ftleraseintentrecord.FrameSize+1, 2, 0)
	if err != nil {
		t.Fatal(err)
	}
	limited = programUnownedIntentPageForTest(t, limited, 0, 0)
	before = limited.Snapshot()
	got, receipt, err = StartDataEraseWithIntent(limited, layout, ledger, profile, nil, 0, 73, completeEraseCut())
	if err != nandblockerasecuts.ErrEraseLimit || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("budget capture got=%+v/%v", receipt, err)
	}
}

func TestStartDataEraseWithIntentForwardsSlotReadRefusals(t *testing.T) {
	for _, payload := range [][]byte{intentErasedMetadataPayload(), make([]byte, ftleraseintentrecord.FrameSize+1)} {
		device := newIntentDevice(t)
		device = programUnownedIntentPageForTest(t, device, 0, 0)
		intent, err := device.CaptureEraseIntent(0, 53)
		if err != nil {
			t.Fatal(err)
		}
		frame, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(intent)
		if err != nil {
			t.Fatal(err)
		}
		slot, err := ftlmetadatarecordslot.Inspect(nandpageprogramcuts.PageState{Bytes: frame[:], Programmed: true})
		if err != nil {
			t.Fatal(err)
		}
		accepted := []ftlmetadatarecordreader.Observation{{Block: 1, Page: 0, Slot: slot}}
		layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1})
		device, _, err = device.ProgramUnownedPage(1, 0, payload, completeProgramCut())
		if err != nil {
			t.Fatal(err)
		}
		wantErr := error(ftlprotectederaseintent.ErrIntentRequired)
		if _, readErr := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0); readErr != nil {
			wantErr = readErr
		}
		before := device.Snapshot()
		got, receipt, gotErr := StartDataEraseWithIntent(device, layout, ledger, profile, accepted, 0, 53, completeEraseCut())
		if gotErr != wantErr || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
			t.Fatalf("slot prefix %02x got=%+v/%v want %v without mutation", payload[0], receipt, gotErr, wantErr)
		}
	}
}

func TestStartDataEraseWithIntentForwardsRawCutRefusal(t *testing.T) {
	device, layout, ledger, profile, accepted := seedCapturedIntent(t, 59, []int64{0})
	before := device.Snapshot()
	got, receipt, err := StartDataEraseWithIntent(device, layout, ledger, profile, accepted, 0, 59, ftlnandrelocation.EraseCut{Kind: 255})
	if err != nandblockerasecuts.ErrInvalidCut || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("invalid cut got=%+v/%v want lower refusal and unchanged device", receipt, err)
	}
}

func FuzzStartDataEraseWithIntentBounded(t *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 1}, {2, 2}, {3, 4, 5}, {0xff, 3, 0x55}} {
		t.Add(seed)
	}
	t.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 64 {
			raw = raw[:64]
		}
		mode, cutByte := byte(0), byte(0)
		if len(raw) > 0 {
			cutByte = raw[0]
		}
		if len(raw) > 1 {
			mode = raw[1] % 4
		}
		device, layout, ledger, profile, accepted := seedCapturedIntent(t, 61, []int64{0})
		if mode == 1 {
			accepted = nil
		}
		if mode == 2 {
			device = programUnownedIntentPageForTest(t, device, 0, 1)
		}
		if mode == 3 {
			intent, err := device.CaptureEraseIntent(0, 62)
			if err != nil {
				t.Fatal(err)
			}
			device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 1, intent, completeProgramCut())
			if err != nil {
				t.Fatal(err)
			}
			second, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 1)
			if err != nil {
				t.Fatal(err)
			}
			accepted = append(accepted, second)
		}
		before := device.Snapshot()
		cut := eraseCutFromByte(cutByte)
		got, receipt, err := StartDataEraseWithIntent(device, layout, ledger, profile, accepted, 0, 61, cut)
		switch mode {
		case 0:
			want, wantReceipt, wantErr := device.EraseBlock(0, cut)
			if err != wantErr || receipt != wantReceipt || !sameSnapshot(got.Snapshot(), want.Snapshot()) {
				t.Fatalf("valid raw=%x got=%+v/%v want=%+v/%v", raw, receipt, err, wantReceipt, wantErr)
			}
		case 1:
			if err != ftleraseintentselector.ErrMissingIntent || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("missing raw=%x got=%+v/%v", raw, receipt, err)
			}
		case 2:
			if err != ftlprotectederaseintent.ErrStaleMaskMismatch || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("drift raw=%x got=%+v/%v", raw, receipt, err)
			}
		case 3:
			if err != ftleraseintentselector.ErrAmbiguousIntent || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("ambiguous raw=%x got=%+v/%v", raw, receipt, err)
			}
		}
	})
}

func seedCapturedIntent(t *testing.T, sequence uint64, stalePages []int64) (ftlnandrelocation.Device, ftlmetadatalayout.Layout, ftlallocationretirement.Ledger, nandinservicereadfaults.Profile, []ftlmetadatarecordreader.Observation) {
	t.Helper()
	layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1})
	device := newIntentDevice(t)
	for _, page := range stalePages {
		device = programUnownedIntentPageForTest(t, device, 0, page)
	}
	intent, err := device.CaptureEraseIntent(0, sequence)
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, completeProgramCut())
	if err != nil {
		t.Fatal(err)
	}
	observation, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
	if err != nil {
		t.Fatal(err)
	}
	return device, layout, ledger, profile, []ftlmetadatarecordreader.Observation{observation}
}

func newIntentDevice(t *testing.T) ftlnandrelocation.Device {
	return newIntentDeviceWithPhysical(t, 6)
}

func newIntentDeviceWithPhysical(t *testing.T, physical int64) ftlnandrelocation.Device {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(1, physical, ftleraseintentrecord.FrameSize+1, 2, 4)
	if err != nil {
		t.Fatal(err)
	}
	return device
}

func intentErasedMetadataPayload() []byte {
	payload := make([]byte, ftleraseintentrecord.FrameSize+1)
	for index := range payload {
		payload[index] = 0xff
	}
	return payload
}

func programUnownedIntentPageForTest(t *testing.T, device ftlnandrelocation.Device, block, page int64) ftlnandrelocation.Device {
	t.Helper()
	payload := make([]byte, ftleraseintentrecord.FrameSize+1)
	for index := range payload {
		payload[index] = byte(0xa0 + page)
	}
	next, receipt, err := device.ProgramUnownedPage(block, page, payload, completeProgramCut())
	if err != nil || receipt.Physical != block*2+page || !receipt.Programmed || !receipt.Acknowledged {
		t.Fatalf("seed unowned intent-page (%d,%d) receipt=%+v err=%v", block, page, receipt, err)
	}
	return next
}

func assertStartEraseCutModel(
	t *testing.T,
	before, after ftlnandrelocation.Snapshot,
	progress ftlnandrelocation.BlockSnapshot,
	receipt ftlnandrelocation.EraseReceipt,
	cut ftlnandrelocation.EraseCut,
) {
	t.Helper()
	cleared := 0
	completed := uint64(0)
	incomplete := false
	acknowledged := false
	switch cut.Kind {
	case nandblockerasecuts.BeforeAccept:
	case nandblockerasecuts.AfterPrefix:
		cleared = cut.PrefixPages
		incomplete = true
	case nandblockerasecuts.AfterMedia:
		cleared, completed = 2, 1
	case nandblockerasecuts.Complete:
		cleared, completed, acknowledged = 2, 1, true
	default:
		t.Fatalf("unsupported oracle cut %+v", cut)
	}
	for page := 0; page < 2; page++ {
		physical := page
		wantBytes := append([]byte(nil), before.Pages[physical].Bytes...)
		wantProgrammed := before.Pages[physical].Programmed
		wantStatus := before.Map.PhysicalStatus[physical]
		if page < cleared {
			for offset := range wantBytes {
				wantBytes[offset] = 0xff
			}
			wantProgrammed = false
			if completed != 0 {
				wantStatus = ftlpagemap.Free
			}
		}
		if !bytes.Equal(after.Pages[physical].Bytes, wantBytes) || after.Pages[physical].Programmed != wantProgrammed || after.Map.PhysicalStatus[physical] != wantStatus {
			t.Fatalf("cut=%+v page=%d got=%+v/%v/%v want bytes=%x marker=%v role=%v", cut, page, after.Pages[physical], after.Pages[physical].Programmed, after.Map.PhysicalStatus[physical], wantBytes, wantProgrammed, wantStatus)
		}
	}
	for physical := 2; physical < len(before.Pages); physical++ {
		if !bytes.Equal(after.Pages[physical].Bytes, before.Pages[physical].Bytes) ||
			after.Pages[physical].Programmed != before.Pages[physical].Programmed ||
			after.Map.PhysicalStatus[physical] != before.Map.PhysicalStatus[physical] {
			t.Fatalf("cut=%+v changed non-target page %d", cut, physical)
		}
	}
	wantReceipt := ftlnandrelocation.EraseReceipt{Block: 0, Released: completed != 0, Acknowledged: acknowledged}
	if progress.CompletedErases != completed || progress.IncompleteErase != incomplete || receipt != wantReceipt {
		t.Fatalf("cut=%+v progress=%+v receipt=%+v want progress=%+v receipt=%+v", cut, progress, receipt, ftlnandrelocation.BlockSnapshot{CompletedErases: completed, IncompleteErase: incomplete}, wantReceipt)
	}
}

func completeEraseCut() ftlnandrelocation.EraseCut {
	return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete}
}

func eraseCutName(cut ftlnandrelocation.EraseCut) string {
	switch cut.Kind {
	case nandblockerasecuts.BeforeAccept:
		return "before_accept"
	case nandblockerasecuts.AfterPrefix:
		return "after_prefix_" + strconv.Itoa(cut.PrefixPages)
	case nandblockerasecuts.AfterMedia:
		return "after_media"
	case nandblockerasecuts.Complete:
		return "complete"
	default:
		return "invalid"
	}
}
