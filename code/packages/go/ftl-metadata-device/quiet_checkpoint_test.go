package ftlmetadatadevice

import (
	"errors"
	"reflect"
	"testing"

	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"

	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
)

func TestCaptureQuietCheckpointEmptyAndSpentWindow(t *testing.T) {
	layout, _, profile := newMetadataStack(t, 3, 6, 2, []int64{1})
	blank := newIntentDevice(t)
	media, err := blank.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	state, err := CaptureQuietCheckpoint(media, layout, profile)
	if err != nil || !reflect.DeepEqual(state, CheckpointState{}) {
		t.Fatalf("blank checkpoint=%+v err=%v", state, err)
	}

	for page := int64(0); page < 2; page++ {
		payload := erasedMetadataPayload()
		payload[0] = byte(page + 1)
		if _, _, err := blank.ProgramUnownedPage(1, page, payload, completeCut()); err != nil {
			t.Fatalf("program spent metadata page %d: %v", page, err)
		}
	}
	spent, err := blank.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	state, err = CaptureQuietCheckpoint(spent, layout, profile)
	if err != nil || state.HasLast || !reflect.DeepEqual(state.Last, ftlmetadatarecordslot.Observation{}) || len(state.Owners) != 0 {
		t.Fatalf("all-spent checkpoint=%+v err=%v", state, err)
	}
}

func TestCaptureQuietCheckpointRetainsLastMixedRecordAndDetachedOwners(t *testing.T) {
	media, layout, profile := settledRecoveryHistoryVariant(t, 1, true, false, 0x28)
	state, err := CaptureQuietCheckpoint(media, layout, profile)
	if err != nil {
		t.Fatalf("capture settled mixed history: %v", err)
	}
	wantOwner := []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 6, PublicationSequence: 3, CompletedErases: 0}}
	if !reflect.DeepEqual(state.Owners, wantOwner) || !state.HasLast || state.Last.Family != ftlmetadatarecordslot.Mapping || state.Last.Mapping != (ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 0, Physical: 6, PriorPublication: 1}) {
		t.Fatalf("quiet checkpoint=%+v", state)
	}
	cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(state.Last)
	if err != nil {
		t.Fatalf("restore exact checkpoint watermark: %v", err)
	}
	nextSequence, err := cursor.NextSequence()
	if err != nil || nextSequence != 4 {
		t.Fatalf("checkpoint successor=%d err=%v", nextSequence, err)
	}
	window, err := ReadCapturedMetadataWindow(media, layout, profile)
	if err != nil {
		t.Fatal(err)
	}
	projected := make([]ftlmappingrecord.Record, 0, len(window.Accepted)+1)
	for _, accepted := range window.Accepted {
		if accepted.Slot.Family == ftlmetadatarecordslot.Mapping {
			projected = append(projected, accepted.Slot.Mapping)
		}
	}
	future := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: nextSequence, Logical: 1, Physical: 7}
	projected = append(projected, future)
	fullOwners, err := ftlmappingreplayowners.ReplayMappingProjection(media.LogicalPages, int64(len(media.Blocks))*media.PagesPerBlock, projected)
	if err != nil {
		t.Fatalf("full mixed owner replay: %v", err)
	}
	suffixOwners, err := ftlmappingreplayowners.ReplayMappingSuffix(media.LogicalPages, int64(len(media.Blocks))*media.PagesPerBlock, nextSequence-1, state.Owners, []ftlmappingrecord.Record{future})
	if err != nil || !reflect.DeepEqual(suffixOwners, fullOwners) {
		t.Fatalf("checkpoint suffix owners=%+v full replay=%+v err=%v", suffixOwners, fullOwners, err)
	}

	state.Owners[0].Physical = 99
	state.Last.Mapping.Sequence = 99
	again, err := CaptureQuietCheckpoint(media, layout, profile)
	if err != nil || !reflect.DeepEqual(again.Owners, wantOwner) || again.Last.Mapping.Sequence != 3 {
		t.Fatalf("checkpoint arrays alias prior result/input: %+v err=%v", again, err)
	}

	lostMedia, lostLayout, lostProfile := settledRecoveryHistoryVariant(t, 1, true, true, 0x28)
	lost, err := CaptureQuietCheckpoint(lostMedia, lostLayout, lostProfile)
	if err != nil || len(lost.Owners) != 0 || !lost.HasLast || lost.Last.Family != ftlmetadatarecordslot.Mapping || lost.Last.Mapping.Kind != ftlmappingrecord.Lose || lost.Last.Mapping.Sequence != 4 {
		t.Fatalf("durable loss checkpoint=%+v err=%v", lost, err)
	}
}

func TestCaptureQuietCheckpointKeepsCurrentIntentAndInterruptedEraseInWindow(t *testing.T) {
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0, 1})
	device, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, completeProgramCut())
	if err != nil || !publication.Durable {
		t.Fatalf("publish current authority=%+v err=%v", publication, err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := CaptureQuietCheckpoint(media, layout, profile); gotErr != ErrCheckpointUnsettledErase || !reflect.DeepEqual(got, CheckpointState{}) {
		t.Fatalf("current generation intent must remain in old stream: %+v err=%v", got, gotErr)
	}

	partial, layout, ledger, profile, accepted := seedCapturedIntent(t, 1, []int64{0, 1})
	partial, receipt, err := StartDataEraseWithIntent(partial, layout, ledger, profile, accepted, 0, 1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil || receipt.Released || receipt.Acknowledged {
		t.Fatalf("start interrupted erase=%+v err=%v", receipt, err)
	}
	media, err = partial.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := CaptureQuietCheckpoint(media, layout, profile); gotErr != ErrCheckpointUnsettledErase || !reflect.DeepEqual(got, CheckpointState{}) {
		t.Fatalf("bound interrupted erase must refuse checkpoint: %+v err=%v", got, gotErr)
	}
}

func TestCaptureQuietCheckpointPreservesLowerOwnerAndIntentRefusals(t *testing.T) {
	media, layout, profile := settledRecoveryHistoryVariant(t, 1, true, false, 0x39)
	unavailable, err := profile.MarkUnavailable(3)
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := CaptureQuietCheckpoint(media, layout, unavailable); !errors.Is(gotErr, ErrUnsettledOwner) || !reflect.DeepEqual(got, CheckpointState{}) {
		t.Fatalf("unreadable current owner lower refusal=%+v err=%v", got, gotErr)
	}

	// The same physical generation is not quiet before the authorized erase,
	// but after an acknowledged physical completion the durable intent is old.
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	device, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, completeProgramCut())
	if err != nil {
		t.Fatal(err)
	}
	window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	if err != nil {
		t.Fatal(err)
	}
	device, receipt, err := StartDataEraseWithIntent(device, layout, ledger, profile, window.Accepted, 0, publication.Sequence, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || !receipt.Released || receipt.Acknowledged {
		t.Fatalf("complete erase with lost ack=%+v err=%v", receipt, err)
	}
	media, err = device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	state, err := CaptureQuietCheckpoint(media, layout, profile)
	if err != nil || !state.HasLast || state.Last.Family != ftlmetadatarecordslot.EraseIntent || state.Last.EraseIntent.Sequence != publication.Sequence || state.Last.EraseIntent.CompletedErases != 0 {
		t.Fatalf("obsolete intent should remain as watermark: %+v err=%v", state, err)
	}
	if !reflect.DeepEqual(state.Last.EraseIntent.Stale, []bool{true, false}) {
		t.Fatalf("last canonical intent lost stale mask: %+v", state.Last)
	}
	state.Last.EraseIntent.Stale[0] = false
	again, err := CaptureQuietCheckpoint(media, layout, profile)
	if err != nil || !reflect.DeepEqual(again.Last.EraseIntent.Stale, []bool{true, false}) {
		t.Fatalf("last intent mask aliases prior result: %+v err=%v", again, err)
	}
}

func FuzzCaptureQuietCheckpointBounded(f *testing.F) {
	for _, seed := range []struct {
		mode  byte
		value byte
	}{{0, 0}, {1, 0x10}, {2, 0x20}, {3, 0x30}, {4, 0x40}} {
		f.Add(seed.mode, seed.value)
	}
	f.Fuzz(func(t *testing.T, mode, value byte) {
		var media ftlnandrelocation.MediaObservation
		var layout ftlmetadatalayout.Layout
		var profile nandinservicereadfaults.Profile
		switch mode % 4 {
		case 0:
			var err error
			layout, _, profile = newMetadataStack(t, 3, 6, 2, []int64{1})
			device := newIntentDevice(t)
			media, err = device.ObserveMedia()
			if err != nil {
				t.Fatal(err)
			}
		case 1:
			media, layout, profile = settledRecoveryHistoryVariant(t, 1, true, false, value)
		case 2:
			media, layout, profile = settledRecoveryHistoryVariant(t, 1, true, true, value)
		case 3:
			device, localLayout, ledger, localProfile := freshPublishTarget(t, []int64{0})
			device, _, err := PublishDataEraseIntent(device, localLayout, ledger, localProfile, 0, completeProgramCut())
			if err != nil {
				t.Fatal(err)
			}
			media, err = device.ObserveMedia()
			if err != nil {
				t.Fatal(err)
			}
			layout, profile = localLayout, localProfile
		}
		state, err := CaptureQuietCheckpoint(media, layout, profile)
		if mode%4 == 3 {
			if err != ErrCheckpointUnsettledErase || !reflect.DeepEqual(state, CheckpointState{}) {
				t.Fatalf("active intent checkpoint=%+v err=%v", state, err)
			}
			return
		}
		if err != nil {
			t.Fatalf("quiet checkpoint mode %d: %v", mode%4, err)
		}
		for index := 1; index < len(state.Owners); index++ {
			if state.Owners[index-1].Logical >= state.Owners[index].Logical {
				t.Fatalf("owners are not ordered: %+v", state.Owners)
			}
		}
	})
}

func TestCaptureQuietCheckpointUsesLastUniqueRecordAfterDuplicateRetry(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	device := newMetadataDevice(t, 2, 8, 2)
	for _, item := range []struct {
		block, page int64
		value       byte
	}{{1, 0, 0x51}, {1, 1, 0x52}, {3, 0, 0x53}} {
		payload := recoveryPage(item.value)
		var err error
		device, _, err = device.ProgramUnownedPage(item.block, item.page, payload, completeCut())
		if err != nil {
			t.Fatal(err)
		}
	}
	for _, record := range []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 6},
		{Kind: ftlmappingrecord.Lose, Sequence: 2, Logical: 0, Physical: 6, PriorPublication: 1},
	} {
		var err error
		device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 0, int64(record.Sequence-1), record, completeCut())
		if err != nil {
			t.Fatal(err)
		}
	}
	intent, err := device.CaptureEraseIntent(1, 3)
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 2, 0, intent, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	if err != nil || len(window.Accepted) != 3 {
		t.Fatalf("pre-erase accepted window=%+v err=%v", window, err)
	}
	device, receipt, err := StartDataEraseWithIntent(device, layout, ledger, profile, window.Accepted, 1, 3, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || !receipt.Released || receipt.Acknowledged {
		t.Fatalf("complete erase=%+v err=%v", receipt, err)
	}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 2, 1, intent, completeCut())
	if err != nil {
		t.Fatalf("program exact lost-ack retry: %v", err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	state, err := CaptureQuietCheckpoint(media, layout, profile)
	if err != nil || !state.HasLast || state.Last.Family != ftlmetadatarecordslot.EraseIntent || state.Last.EraseIntent.Sequence != 3 || state.Last.EraseIntent.CompletedErases != 0 || len(state.Owners) != 0 {
		t.Fatalf("duplicate retry changed last unique frame or owners: %+v err=%v", state, err)
	}
}

func TestCaptureQuietCheckpointPreservesMissingAndAmbiguousIntentRefusals(t *testing.T) {
	missing, layout, _, profile := freshPublishTarget(t, []int64{0, 1})
	missing, _, err := missing.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	media, err := missing.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := CaptureQuietCheckpoint(media, layout, profile); gotErr != ftleraseintentselector.ErrMissingIntent || !reflect.DeepEqual(got, CheckpointState{}) {
		t.Fatalf("unbound interrupted erase lower refusal=%+v err=%v", got, gotErr)
	}

	ambiguous, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	first, err := ambiguous.CaptureEraseIntent(0, 1)
	if err != nil {
		t.Fatal(err)
	}
	ambiguous = programCapturedIntent(t, ambiguous, layout, ledger, profile, 0, first, completeProgramCut())
	second, err := ambiguous.CaptureEraseIntent(0, 2)
	if err != nil {
		t.Fatal(err)
	}
	second.Stale[1] = true
	ambiguous = programCapturedIntent(t, ambiguous, layout, ledger, profile, 1, second, completeProgramCut())
	ambiguous, _, err = ambiguous.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	media, err = ambiguous.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := CaptureQuietCheckpoint(media, layout, profile); gotErr != ftleraseintentselector.ErrAmbiguousIntent || !reflect.DeepEqual(got, CheckpointState{}) {
		t.Fatalf("ambiguous current intent lower refusal=%+v err=%v", got, gotErr)
	}
}
