package ftlmetadatadevice

import (
	"errors"
	"reflect"
	"testing"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlterminalowner "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestPrepareCapturedRecoveryPreservesMixedRanksAndInterruptedRoles(t *testing.T) {
	media, layout, profile := settledRecoveryHistory(t)
	before := cloneMediaObservationForTest(media)
	prepared, err := PrepareCapturedRecovery(media, layout, profile)
	if err != nil {
		t.Fatalf("prepare captured mixed history: %v", err)
	}
	if sequence, ok := prepared.Window.Cursor.LastSequence(); !ok || sequence != 3 || len(prepared.Window.Accepted) != 3 {
		t.Fatalf("accepted window lost mixed ranks: %+v", prepared.Window)
	}
	if !prepared.Window.HasNext || prepared.Window.Next != (MetadataSlotAddress{Block: 2, Page: 1}) {
		t.Fatalf("append point=%+v/%t", prepared.Window.Next, prepared.Window.HasNext)
	}
	want := ftlpagemap.Snapshot{
		LogicalToPhysical: []int64{6, -1},
		PhysicalStatus: []ftlpagemap.PhysicalStatus{
			ftlpagemap.Stale, ftlpagemap.Stale, // committed metadata records
			ftlpagemap.Stale, ftlpagemap.Stale, // intent recovers pre-erase stale roles
			ftlpagemap.Stale, ftlpagemap.Free, // metadata record, erased metadata slot
			ftlpagemap.Live, ftlpagemap.Free,
		},
	}
	if !reflect.DeepEqual(prepared.PageMap, want) {
		t.Fatalf("settled snapshot=%+v want=%+v", prepared.PageMap, want)
	}
	if !reflect.DeepEqual(media, before) {
		t.Fatal("preparation modified its physical capture")
	}
	prepared.PageMap.LogicalToPhysical[0] = 99
	prepared.PageMap.PhysicalStatus[0] = ftlpagemap.Live
	prepared.Window.Accepted[1].Slot.EraseIntent.Stale[0] = false
	again, err := PrepareCapturedRecovery(media, layout, profile)
	if err != nil || !reflect.DeepEqual(again.PageMap, want) || !again.Window.Accepted[1].Slot.EraseIntent.Stale[0] {
		t.Fatalf("returned arrays alias media or another result: %+v err=%v", again, err)
	}
}

func TestPrepareCapturedRecoveryRefusesUnreadableOwnerUntilDurableLoss(t *testing.T) {
	media, layout, profile := settledRecoveryHistory(t)
	unavailable, err := profile.MarkUnavailable(3)
	if err != nil {
		t.Fatal(err)
	}
	prepared, err := PrepareCapturedRecovery(media, layout, unavailable)
	var ownerErr UnsettledOwnerError
	if !errors.Is(err, ErrUnsettledOwner) || !errors.As(err, &ownerErr) || ownerErr.Logical != 0 || !reflect.DeepEqual(prepared, PreparedRecovery{}) {
		t.Fatalf("unreadable owner refusal=%+v err=%v", prepared, err)
	}

	// A loss at rank 4 names the mapping publication at original mixed rank 3.
	// Add it to the next erased reserved slot, then capture and replay again.
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	device := reconstructHistoryDevice(t, media)
	loss := ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 4, Logical: 0, Physical: 6, CompletedErases: 0, PriorPublication: 3}
	device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 2, 1, loss, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatalf("publish loss of rank-three owner: %v", err)
	}
	media, err = device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	prepared, err = PrepareCapturedRecovery(media, layout, unavailable)
	if err != nil {
		t.Fatalf("durable loss should settle unreadable owner: %v", err)
	}
	wantMap := []int64{-1, -1}
	if !reflect.DeepEqual(prepared.PageMap.LogicalToPhysical, wantMap) || prepared.PageMap.PhysicalStatus[6] != ftlpagemap.Stale {
		t.Fatalf("lost owner snapshot=%+v", prepared.PageMap)
	}
}

func TestPrepareCapturedRecoveryCompletesLostAckEraseAndPreservesErrorOrder(t *testing.T) {
	media, layout, profile := settledRecoveryHistory(t)
	device := reconstructHistoryDevice(t, media)
	device, receipt, err := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || !receipt.Released || receipt.Acknowledged {
		t.Fatalf("complete erase with lost ack: receipt=%+v err=%v", receipt, err)
	}
	completed, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	prepared, err := PrepareCapturedRecovery(completed, layout, profile)
	if err != nil {
		t.Fatalf("settle completed media: %v", err)
	}
	if prepared.PageMap.PhysicalStatus[2] != ftlpagemap.Free || prepared.PageMap.PhysicalStatus[3] != ftlpagemap.Free {
		t.Fatalf("completed erase must release stale roles: %+v", prepared.PageMap.PhysicalStatus)
	}

	var zeroLayout ftlmetadatalayout.Layout
	invalidProfile := nandinservicereadfaults.Profile{}
	if got, gotErr := PrepareCapturedRecovery(ftlnandrelocation.MediaObservation{}, zeroLayout, invalidProfile); !errors.Is(gotErr, ftlmetadatalayout.ErrUnconfigured) || !reflect.DeepEqual(got, PreparedRecovery{}) {
		t.Fatalf("layout must remain first refusal: %+v/%v", got, gotErr)
	}
	badMedia := completed
	badMedia.Blocks = append([]nandblockerasecuts.Block(nil), completed.Blocks...)
	badMedia.Blocks[3].Pages = badMedia.Blocks[3].Pages[:1]
	if got, gotErr := PrepareCapturedRecovery(badMedia, layout, profile); !errors.Is(gotErr, ftlterminalowner.ErrMalformedPhysicalEvidence) || !reflect.DeepEqual(got, PreparedRecovery{}) {
		t.Fatalf("whole image qualification refusal=%+v/%v", got, gotErr)
	}
}

func TestPrepareCapturedRecoveryModelRankGaps(t *testing.T) {
	media, layout, profile := settledRecoveryHistory(t)
	window, err := ReadCapturedMetadataWindow(media, layout, profile)
	if err != nil {
		t.Fatal(err)
	}
	projection := make([]ftlmappingrecord.Record, 0, 2)
	for _, observation := range window.Accepted {
		if observation.Slot.Family == ftlmetadatarecordslot.Mapping {
			projection = append(projection, observation.Slot.Mapping)
		}
	}
	if len(projection) != 2 || projection[0].Sequence != 1 || projection[1].Sequence != 3 {
		t.Fatalf("mixed mapping projection=%+v", projection)
	}
	owners, err := ftlmappingreplayowners.ReplayMappingProjection(media.LogicalPages, int64(len(media.Blocks))*media.PagesPerBlock, projection)
	if err != nil || !reflect.DeepEqual(owners, []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 6, PublicationSequence: 3}}) {
		t.Fatalf("mapping projection=%+v err=%v", owners, err)
	}
}

func TestPrepareCapturedRecoverySeededIndependentModel(t *testing.T) {
	for sample := 0; sample < 96; sample++ {
		mode := byte(sample*37 + sample/3)
		complete := mode&1 != 0
		includeLoss := mode&2 != 0
		prefix := int((mode >> 2) & 1)
		media, layout, profile := settledRecoveryHistoryVariant(t, prefix, complete, includeLoss, byte(sample))
		unavailable := mode&4 != 0
		if unavailable {
			var err error
			profile, err = profile.MarkUnavailable(3)
			if err != nil {
				t.Fatal(err)
			}
		}
		want, wantErr := modelSettledRecovery(media, includeLoss, unavailable)
		got, gotErr := PrepareCapturedRecovery(media, layout, profile)
		if !sameRecoveryResult(got, gotErr, want, wantErr) {
			t.Fatalf("seeded sample=%d complete=%t prefix=%d loss=%t unavailable=%t got=%+v/%v model=%+v/%v", sample, complete, prefix, includeLoss, unavailable, got, gotErr, want, wantErr)
		}
	}
}

func FuzzPrepareCapturedRecoveryHistories(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 1}, {2, 4, 8}, {3, 7, 11, 19}, {255, 2, 1}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 16 {
			input = input[:16]
		}
		var mode byte
		if len(input) != 0 {
			mode = input[0]
		}
		complete := mode&1 != 0
		includeLoss := mode&2 != 0
		prefix := int((mode >> 2) & 1)
		payloadSeed := byte(0x30)
		if len(input) > 1 {
			payloadSeed = input[1]
		}
		media, layout, profile := settledRecoveryHistoryVariant(t, prefix, complete, includeLoss, payloadSeed)
		unavailable := mode&4 != 0
		if unavailable {
			var err error
			profile, err = profile.MarkUnavailable(3)
			if err != nil {
				t.Fatal(err)
			}
		}
		want, wantErr := modelSettledRecovery(media, includeLoss, unavailable)
		got, gotErr := PrepareCapturedRecovery(media, layout, profile)
		if !sameRecoveryResult(got, gotErr, want, wantErr) {
			t.Fatalf("seeded media mismatch input=%x got=%+v/%v model=%+v/%v", input, got, gotErr, want, wantErr)
		}
	})
}

func modelSettledRecovery(media ftlnandrelocation.MediaObservation, includeLoss, unavailable bool) (PreparedRecovery, error) {
	if unavailable && !includeLoss {
		return PreparedRecovery{}, UnsettledOwnerError{Logical: 0}
	}
	physicalCount := int(media.PagesPerBlock) * len(media.Blocks)
	snapshot := ftlpagemap.Snapshot{LogicalToPhysical: []int64{-1, -1}, PhysicalStatus: make([]ftlpagemap.PhysicalStatus, physicalCount)}
	for blockIndex, block := range media.Blocks {
		first := blockIndex * int(media.PagesPerBlock)
		for pageIndex, page := range block.Pages {
			status := ftlpagemap.Free
			if blockIndex == 1 && block.IncompleteErase {
				// The committed retained intent records both pre-erase pages stale.
				status = ftlpagemap.Stale
			} else if page.Programmed {
				status = ftlpagemap.Stale
			}
			snapshot.PhysicalStatus[first+pageIndex] = status
		}
	}
	if !includeLoss {
		snapshot.LogicalToPhysical[0] = 6
		snapshot.PhysicalStatus[6] = ftlpagemap.Live
	} else {
		snapshot.PhysicalStatus[6] = ftlpagemap.Stale
	}
	window := MetadataAppendWindow{}
	if includeLoss {
		window.Accepted = make([]ftlmetadatarecordreader.Observation, 4)
	} else {
		window.Accepted = make([]ftlmetadatarecordreader.Observation, 3)
	}
	if includeLoss {
		window.Next = MetadataSlotAddress{}
	} else {
		window.Next = MetadataSlotAddress{Block: 2, Page: 1}
		window.HasNext = true
	}
	return PreparedRecovery{PageMap: snapshot, Window: window}, nil
}

func sameRecoveryResult(got PreparedRecovery, gotErr error, want PreparedRecovery, wantErr error) bool {
	if wantErr != nil {
		return errors.Is(gotErr, ErrUnsettledOwner) && gotErr.Error() == wantErr.Error() && reflect.DeepEqual(got, PreparedRecovery{})
	}
	if gotErr != nil || !reflect.DeepEqual(got.PageMap, want.PageMap) || got.Window.HasNext != want.Window.HasNext || got.Window.Next != want.Window.Next || len(got.Window.Accepted) != len(want.Window.Accepted) {
		return false
	}
	sequence, ok := got.Window.Cursor.LastSequence()
	wantSequence := uint64(3)
	if len(want.Window.Accepted) == 4 {
		wantSequence = 4
	}
	return ok && sequence == wantSequence
}

func settledRecoveryHistory(t *testing.T) (ftlnandrelocation.MediaObservation, ftlmetadatalayout.Layout, nandinservicereadfaults.Profile) {
	t.Helper()
	return settledRecoveryHistoryVariant(t, 1, false, false, 0x10)
}

func settledRecoveryHistoryVariant(t *testing.T, prefix int, complete, includeLoss bool, payloadSeed byte) (ftlnandrelocation.MediaObservation, ftlmetadatalayout.Layout, nandinservicereadfaults.Profile) {
	t.Helper()
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	device := newMetadataDevice(t, 2, 8, 2)
	var err error
	for index := 0; index < 3; index++ {
		payload := recoveryPage(payloadSeed + byte(index))
		device, _, err = WriteData(device, layout, ledger, 0, payload, completeCut())
		if err != nil {
			t.Fatalf("seed data transition: %v", err)
		}
	}
	// Original mixed stream ranks are mapping 1, intent 2, mapping 3.
	first := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 2, Block: 1, Stale: []bool{true, true}}
	last := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 0, Physical: 6, PriorPublication: 1}
	device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 0, 0, first, completeCut())
	if err != nil {
		t.Fatalf("program first mapping: %v", err)
	}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 0, 1, intent, completeCut())
	if err != nil {
		t.Fatalf("program erase intent: %v", err)
	}
	device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 2, 0, last, completeCut())
	if err != nil {
		t.Fatalf("program rank-three mapping: %v", err)
	}
	if complete {
		device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	} else {
		device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
	}
	if err != nil {
		t.Fatalf("erase target block: %v", err)
	}
	if includeLoss {
		loss := ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 4, Logical: 0, Physical: 6, PriorPublication: 3}
		device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 2, 1, loss, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatalf("program final durable loss: %v", err)
		}
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return media, layout, profile
}

func reconstructHistoryDevice(t *testing.T, media ftlnandrelocation.MediaObservation) ftlnandrelocation.Device {
	t.Helper()
	// Test histories use only page-map/marker roles from a known construction.
	device := newMetadataDevice(t, 2, 8, 2)
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	for _, payload := range [][]byte{recoveryPage(0x11), recoveryPage(0x22), recoveryPage(0x33)} {
		var err error
		device, _, err = WriteData(device, layout, ledger, 0, payload, completeCut())
		if err != nil {
			t.Fatal(err)
		}
	}
	for _, item := range []struct {
		block, page int64
		record      ftlmappingrecord.Record
		intent      *ftleraseroleevidence.RetainedIntent
	}{
		{block: 0, page: 0, record: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}},
		{block: 2, page: 0, record: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 0, Physical: 6, PriorPublication: 1}},
	} {
		var err error
		device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, item.block, item.page, item.record, completeCut())
		if err != nil {
			t.Fatal(err)
		}
	}
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 2, Block: 1, Stale: []bool{true, true}}
	var err error
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 0, 1, intent, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	cutPages := 1
	if media.Blocks[1].IncompleteErase {
		device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: cutPages})
		if err != nil {
			t.Fatal(err)
		}
	} else {
		device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
		if err != nil {
			t.Fatal(err)
		}
	}
	return device
}

func recoveryPage(value byte) []byte {
	payload := make([]byte, metadataRecordPageSize)
	for index := range payload {
		payload[index] = value
	}
	return payload
}

func cloneMediaObservationForTest(media ftlnandrelocation.MediaObservation) ftlnandrelocation.MediaObservation {
	copyMedia := media
	copyMedia.Blocks = make([]nandblockerasecuts.Block, len(media.Blocks))
	for block, source := range media.Blocks {
		copyMedia.Blocks[block] = source
		copyMedia.Blocks[block].Pages = make([]nandblockerasecuts.Page, len(source.Pages))
		for page, sourcePage := range source.Pages {
			copyMedia.Blocks[block].Pages[page] = sourcePage
			copyMedia.Blocks[block].Pages[page].Bytes = append([]byte(nil), sourcePage.Bytes...)
		}
	}
	return copyMedia
}
