package ftlmetadatadevice

import (
	"errors"
	"math/rand"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func metadataWindowStack(t *testing.T) (ftlmetadatalayout.Layout, ftlallocationretirement.Ledger, nandinservicereadfaults.Profile) {
	t.Helper()
	return newMetadataStack(t, 3, 6, 2, []int64{0, 2})
}

func metadataWindowDevice(t *testing.T) ftlnandrelocation.Device {
	t.Helper()
	return newMetadataDevice(t, 1, 6, 2)
}

func metadataWindowMapping(sequence uint64) ftlmappingrecord.Record {
	return ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: int64(sequence), Physical: 0}
}

func programWindowMapping(t *testing.T, device ftlnandrelocation.Device, layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger, profile nandinservicereadfaults.Profile, block, page int64, sequence uint64, cut nandpageprogramcuts.Cut) (ftlnandrelocation.Device, ftlnandrelocation.UnownedProgramReceipt) {
	t.Helper()
	next, receipt, err := ProgramMetadataSlot(device, layout, ledger, profile, block, page, metadataWindowMapping(sequence), ftlnandrelocation.Cut(cut))
	if err != nil {
		t.Fatalf("program mapping (%d,%d) sequence %d: %v", block, page, sequence, err)
	}
	return next, receipt
}

func programWindowIntent(t *testing.T, device ftlnandrelocation.Device, layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger, profile nandinservicereadfaults.Profile, block, page int64, sequence uint64, cut nandpageprogramcuts.Cut) ftlnandrelocation.Device {
	t.Helper()
	intent := ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: 1, Stale: []bool{true, false}}
	next, _, err := ProgramEraseIntentSlot(device, layout, ledger, profile, block, page, intent, ftlnandrelocation.Cut(cut))
	if err != nil {
		t.Fatalf("program intent (%d,%d) sequence %d: %v", block, page, sequence, err)
	}
	return next
}

func TestReadAppendWindowBlankAndFullReservations(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	blankDevice := metadataWindowDevice(t)
	blankBefore := blankDevice.Snapshot()
	blank, err := ReadAppendOnlyMetadataWindow(blankDevice, layout, ledger, profile)
	if err != nil || len(blank.Accepted) != 0 || blank.Cursor != (ftlmetadatareplayorder.Cursor{}) || !blank.HasNext || blank.Next != (MetadataSlotAddress{Block: 0, Page: 0}) {
		t.Fatalf("blank window=%+v err=%v", blank, err)
	}

	device := metadataWindowDevice(t)
	for index, address := range []MetadataSlotAddress{{0, 0}, {0, 1}, {2, 0}, {2, 1}} {
		device, _ = programWindowMapping(t, device, layout, ledger, profile, address.Block, address.Page, uint64(index+1), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	}
	fullBefore := device.Snapshot()
	full, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	sequence, hasSequence := full.Cursor.LastSequence()
	if err != nil || len(full.Accepted) != 4 || !hasSequence || sequence != 4 || full.HasNext || full.Next != (MetadataSlotAddress{}) {
		t.Fatalf("full reservation window=%+v err=%v", full, err)
	}
	if !sameSnapshot(blankDevice.Snapshot(), blankBefore) || !sameSnapshot(device.Snapshot(), fullBefore) {
		t.Fatal("read-only window scan changed a retained device")
	}
}

func TestReadAppendWindowSpentPrefixAfterMediaDuplicateAndPhysicalOrder(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	var lostAck ftlnandrelocation.UnownedProgramReceipt
	device, lostAck = programWindowMapping(t, device, layout, ledger, profile, 0, 1, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if !lostAck.Programmed || lostAck.Acknowledged {
		t.Fatalf("after-media commit receipt=%+v; want programmed with lost acknowledgment", lostAck)
	}
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 2, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	if err != nil || len(window.Accepted) != 1 || !window.HasNext || window.Next != (MetadataSlotAddress{Block: 2, Page: 1}) {
		t.Fatalf("spent/after-media/duplicate window=%+v err=%v", window, err)
	}
	if window.Accepted[0].Block != 0 || window.Accepted[0].Page != 1 || window.Accepted[0].Slot.Mapping.Sequence != 1 {
		t.Fatalf("accepted prefix=%+v", window.Accepted)
	}
	if seq, ok := window.Cursor.LastSequence(); !ok || seq != 1 {
		t.Fatalf("duplicate advanced cursor: sequence=%d/%t", seq, ok)
	}
}

func TestReadAppendWindowDuplicateAcrossBlockBoundaryAndDetachedMask(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	device = programWindowIntent(t, device, layout, ledger, profile, 0, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	device = programWindowIntent(t, device, layout, ledger, profile, 0, 1, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	// The identical frame at the first slot of the next reserved block is an
	// exact duplicate, despite the intervening physical data block.
	device = programWindowIntent(t, device, layout, ledger, profile, 2, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	if err != nil || len(window.Accepted) != 1 || !window.HasNext || window.Next != (MetadataSlotAddress{Block: 2, Page: 1}) {
		t.Fatalf("cross-block duplicate window=%+v err=%v", window, err)
	}
	if window.Accepted[0].Slot.Family != ftlmetadatarecordslot.EraseIntent || !reflect.DeepEqual(window.Accepted[0].Slot.EraseIntent.Stale, []bool{true, false}) {
		t.Fatalf("accepted erase-intent observation=%+v", window.Accepted)
	}
	window.Accepted[0].Slot.EraseIntent.Stale[0] = false
	again, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	if err != nil || !reflect.DeepEqual(again.Accepted[0].Slot.EraseIntent.Stale, []bool{true, false}) {
		t.Fatalf("window mask aliases media or another scan: %+v/%v", again, err)
	}
}

func TestReadAppendWindowRejectsSpentOrCommittedAfterErased(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	for _, tc := range []struct {
		name  string
		later func(ftlnandrelocation.Device) ftlnandrelocation.Device
	}{
		{"spent", func(device ftlnandrelocation.Device) ftlnandrelocation.Device {
			return programWindowIntent(t, device, layout, ledger, profile, 0, 1, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
		}},
		{"committed", func(device ftlnandrelocation.Device) ftlnandrelocation.Device {
			device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 1, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			return device
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			device := tc.later(metadataWindowDevice(t))
			before := device.Snapshot()
			window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
			if err != ErrMetadataSlotAfterErased || !reflect.DeepEqual(window, MetadataAppendWindow{}) || !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("append hole window=%+v err=%v", window, err)
			}
		})
	}
}

func TestReadAppendWindowReadsUnreadableSuffixBeforeReturningGap(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	unavailable, err := profile.MarkUnavailable(2)
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	window, gotErr := ReadAppendOnlyMetadataWindow(device, layout, ledger, unavailable)
	if gotErr != nandinservicereadfaults.ErrBlockUnavailable || !reflect.DeepEqual(window, MetadataAppendWindow{}) || !sameSnapshot(device.Snapshot(), before) {
		t.Fatalf("suffix must be read even after known gap: window=%+v err=%v", window, gotErr)
	}
}

func TestReadAppendWindowReturnsLateSequenceRefusalAsZero(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 1, 3, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	unavailable, unavailableErr := profile.MarkUnavailable(2)
	if unavailableErr != nil {
		t.Fatal(unavailableErr)
	}
	before := device.Snapshot()
	window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, unavailable)
	if err == nil || !reflect.DeepEqual(window, MetadataAppendWindow{}) || !sameSnapshot(device.Snapshot(), before) {
		t.Fatalf("late sequence gap must return zero window: %+v/%v", window, err)
	}
	if !errors.Is(err, ftlmetadatareplayorder.ErrGap) {
		t.Fatalf("late refusal=%v want replay-order gap", err)
	}
}

func TestReadAppendWindowHandsRealAuthorityToFencedErase(t *testing.T) {
	device, layout, ledger, profile, _ := seedCapturedIntent(t, 1, []int64{0})
	window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	if err != nil || len(window.Accepted) != 1 || !window.HasNext || window.Next != (MetadataSlotAddress{Block: 1, Page: 1}) {
		t.Fatalf("read installed authority=%+v/%v", window, err)
	}
	before := device.Snapshot()
	maskBefore := append([]bool(nil), window.Accepted[0].Slot.EraseIntent.Stale...)
	got, receipt, err := StartDataEraseWithIntent(device, layout, ledger, profile, window.Accepted, 0, 1, completeEraseCut())
	if !reflect.DeepEqual(window.Accepted[0].Slot.EraseIntent.Stale, maskBefore) {
		t.Fatal("fenced erase changed the accepted window mask")
	}
	if err != nil || !receipt.Released || !receipt.Acknowledged || got.ReclamationSnapshot().Blocks[0].CompletedErases != 1 {
		t.Fatalf("fenced erase from scanned window receipt=%+v err=%v", receipt, err)
	}
	if !sameSnapshot(device.Snapshot(), before) {
		t.Fatal("fenced erase mutated retained pre-window device")
	}
}

func TestReadAppendWindowMatchesIndependentRawOrderedModel(t *testing.T) {
	random := rand.New(rand.NewSource(0x5e3b3c5a))
	layout, ledger, profile := metadataWindowStack(t)
	for trial := 0; trial < 256; trial++ {
		device := metadataWindowDevice(t)
		sequence := uint64(1)
		stopped := false
		for _, address := range []MetadataSlotAddress{{0, 0}, {0, 1}, {2, 0}, {2, 1}} {
			if stopped {
				continue
			}
			switch random.Intn(4) {
			case 0:
				stopped = true
			case 1:
				device, _ = programWindowMapping(t, device, layout, ledger, profile, address.Block, address.Page, sequence, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
				sequence++
			case 2:
				device, _ = programWindowMapping(t, device, layout, ledger, profile, address.Block, address.Page, sequence, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
				sequence++
			default:
				device, _ = programWindowMapping(t, device, layout, ledger, profile, address.Block, address.Page, sequence, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
				sequence++
			}
		}
		want, wantErr := modelMetadataAppendWindow(device, layout)
		got, gotErr := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
		if !sameWindow(got, want) || !sameErrorClass(gotErr, wantErr) {
			t.Fatalf("trial %d window=%+v/%v model=%+v/%v", trial, got, gotErr, want, wantErr)
		}
		media, captureErr := device.ObserveMedia()
		if captureErr != nil {
			t.Fatal(captureErr)
		}
		captured, capturedErr := ReadCapturedMetadataWindow(media, layout, profile)
		if !sameWindow(captured, got) || capturedErr != gotErr {
			t.Fatalf("trial %d raw capture=%+v/%v installed=%+v/%v", trial, captured, capturedErr, got, gotErr)
		}
	}
}

func FuzzReadAppendOnlyMetadataWindowBounded(f *testing.F) {
	for _, seed := range [][]byte{
		{}, {1}, {1, 1, 1, 1}, {3, 1, 1, 0}, {2, 3, 1, 1}, {1, 0, 1, 2, 3},
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 32 {
			raw = raw[:32]
		}
		layout, ledger, profile := metadataWindowStack(t)
		device := metadataWindowDevice(t)
		sequence := uint64(1)
		last := ftlmappingrecord.Record{}
		for index, address := range []MetadataSlotAddress{{0, 0}, {0, 1}, {2, 0}, {2, 1}} {
			mode := byte(0)
			if index < len(raw) {
				mode = raw[index] % 4
			}
			switch mode {
			case 0: // leave erased
			case 1: // consume a spent page
				device, _ = programWindowMapping(t, device, layout, ledger, profile, address.Block, address.Page, sequence, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
				sequence++
			case 2: // commit next sequence, without an acknowledgement
				last = metadataWindowMapping(sequence)
				var err error
				device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, address.Block, address.Page, last, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
				if err != nil {
					t.Fatal(err)
				}
				sequence++
			case 3: // retry exact prior frame, or sequence one initially
				if last.Sequence == 0 {
					last = metadataWindowMapping(sequence)
					sequence++
				}
				var err error
				device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, address.Block, address.Page, last, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
				if err != nil {
					t.Fatal(err)
				}
			}
		}
		want, wantErr := modelMetadataAppendWindow(device, layout)
		got, gotErr := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
		if !sameWindow(got, want) || !sameErrorClass(gotErr, wantErr) {
			t.Fatalf("raw=%x window=%+v/%v model=%+v/%v", raw, got, gotErr, want, wantErr)
		}
		media, captureErr := device.ObserveMedia()
		if captureErr != nil {
			t.Fatal(captureErr)
		}
		captured, capturedErr := ReadCapturedMetadataWindow(media, layout, profile)
		if !sameWindow(captured, got) || capturedErr != gotErr {
			t.Fatalf("raw=%x captured=%+v/%v installed=%+v/%v", raw, captured, capturedErr, got, gotErr)
		}
	})
}

func modelMetadataAppendWindow(device ftlnandrelocation.Device, layout ftlmetadatalayout.Layout) (MetadataAppendWindow, error) {
	_, metadata, err := layout.BlockFence()
	if err != nil {
		return MetadataAppendWindow{}, err
	}
	var window MetadataAppendWindow
	var first MetadataSlotAddress
	erasedSeen := false
	for block, reserved := range metadata {
		if !reserved {
			continue
		}
		physical, readErr := device.ObserveBlock(int64(block))
		if readErr != nil {
			return MetadataAppendWindow{}, readErr
		}
		for page, raw := range physical.Pages {
			slot, inspectErr := ftlmetadatarecordslot.Inspect(nandpageprogramcuts.PageState{Bytes: raw.Bytes, Programmed: raw.Programmed})
			if inspectErr != nil {
				return MetadataAppendWindow{}, inspectErr
			}
			observation := ftlmetadatarecordreader.Observation{Block: int64(block), Page: int64(page), CompletedErases: physical.CompletedErases, Slot: slot}
			switch slot.State {
			case ftlmappingrecordpage.Erased:
				if !erasedSeen {
					first = MetadataSlotAddress{Block: int64(block), Page: int64(page)}
					erasedSeen = true
				}
			case ftlmappingrecordpage.Spent:
				if erasedSeen {
					return MetadataAppendWindow{}, ErrMetadataSlotAfterErased
				}
			case ftlmappingrecordpage.Committed:
				if erasedSeen {
					return MetadataAppendWindow{}, ErrMetadataSlotAfterErased
				}
				cursor, outcome, admitErr := ftlmetadatareplayorder.Admit(window.Cursor, slot)
				if admitErr != nil {
					return MetadataAppendWindow{}, admitErr
				}
				window.Cursor = cursor
				if outcome.Kind == ftlmetadatareplayorder.Accepted {
					window.Accepted = append(window.Accepted, observation)
				}
			}
		}
	}
	if erasedSeen {
		window.HasNext = true
		window.Next = first
	}
	return window, nil
}

func sameWindow(left, right MetadataAppendWindow) bool {
	return reflect.DeepEqual(left, right)
}
