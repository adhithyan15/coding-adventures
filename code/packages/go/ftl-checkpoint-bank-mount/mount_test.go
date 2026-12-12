package ftlcheckpointbankmount

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type bankFixture struct {
	media       map[ftlcheckpointlayout.Slot]nandpageprogramcuts.PageState
	reservation ftlcheckpointlayout.Reservation
}

func fixtureLayout(t testing.TB) ftlcheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(4, 8, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlcheckpointlayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	return layout
}

func emptyRecordFrame(t testing.TB) []byte {
	t.Helper()
	frame, err := ftlcheckpointrecord.Encode(ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: 4})
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func makeBank(t testing.TB, layout ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, suffix map[int]nandpageprogramcuts.PageState) bankFixture {
	t.Helper()
	return makeBankFrame(t, layout, bank, generation, emptyRecordFrame(t), suffix)
}

func makeBankFrame(t testing.TB, layout ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, frame []byte, suffix map[int]nandpageprogramcuts.PageState) bankFixture {
	t.Helper()
	checkpoint, err := ftlcheckpointrecord.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	mixedSequence := uint64(0)
	if checkpoint.HasLast {
		cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(checkpoint.Last)
		if err != nil {
			t.Fatal(err)
		}
		mixedSequence, _ = cursor.LastSequence()
	}
	reservation, err := layout.Reserve(bank, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	media := make(map[ftlcheckpointlayout.Slot]nandpageprogramcuts.PageState)
	for index, packed := range mustPack(t, frame) {
		page, err := nandpageprogramcuts.Apply(53, erasedPage(), packed[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		media[reservation.Fragments[index]] = page.State
	}
	authority := ftlcheckpointbankauthority.Record{Bank: uint8(bank), Generation: generation, MixedSequence: mixedSequence, CheckpointLength: uint32(len(frame)), CheckpointChecksum: uint32(frame[len(frame)-4]) | uint32(frame[len(frame)-3])<<8 | uint32(frame[len(frame)-2])<<16 | uint32(frame[len(frame)-1])<<24}
	page, err := ftlcheckpointauthoritypage.Program(erasedPage(), authority, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Authority] = page.State
	capacity, err := layout.SuffixCapacity(bank, int64(len(frame)))
	if err != nil {
		t.Fatal(err)
	}
	suffixReservation, err := layout.Reserve(bank, int64(len(frame)), capacity)
	if err != nil {
		t.Fatal(err)
	}
	for index := range suffixReservation.Suffix {
		state, ok := suffix[index]
		if !ok {
			state = erasedPage()
		}
		media[suffixReservation.Suffix[index]] = state
	}
	return bankFixture{media: media, reservation: suffixReservation}
}

func mustPack(t testing.TB, frame []byte) [][ftlfragments.SlotSize]byte {
	t.Helper()
	pages, err := ftlfragments.Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	return pages
}

func mappingPage(t testing.TB, row ftlmappingrecord.Record) nandpageprogramcuts.PageState {
	t.Helper()
	page, err := ftlmappingrecordpage.Program(erasedPage(), row, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	return page.State
}

func intentPage(t testing.TB, sequence uint64) nandpageprogramcuts.PageState {
	t.Helper()
	return intentPageWithMask(t, sequence, []bool{true, false, false, false, false, false, false, false})
}

func intentPageWithMask(t testing.TB, sequence uint64, stale []bool) nandpageprogramcuts.PageState {
	return intentPageWithGeneration(t, sequence, 0, stale)
}

func intentPageWithGeneration(t testing.TB, sequence, completedErases uint64, stale []bool) nandpageprogramcuts.PageState {
	t.Helper()
	row := ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: 2, CompletedErases: completedErases, Stale: append([]bool(nil), stale...)}
	encoded, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(row)
	if err != nil {
		t.Fatal(err)
	}
	page, err := nandpageprogramcuts.Apply(53, erasedPage(), encoded[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	return page.State
}

func TestMountedLastAndSuffixIntentsTrackAcceptedPhysicalOrder(t *testing.T) {
	layout := fixtureLayout(t)
	selected := makeBank(t, layout, ftlcheckpointlayout.BankA, 7, map[int]nandpageprogramcuts.PageState{
		0: intentPage(t, 1),
		1: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 2, Logical: 0, Physical: 2}),
		2: intentPageWithGeneration(t, 3, 1, []bool{false, true, false, false, false, false, false, false}),
		3: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 4, Logical: 1, Physical: 3}),
	})
	other := makeBank(t, layout, ftlcheckpointlayout.BankB, 6, nil)
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		if page, ok := other.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	wantIntents := []ftleraseroleevidence.RetainedIntent{
		{Sequence: 1, Block: 2, Stale: []bool{true, false, false, false, false, false, false, false}},
		{Sequence: 3, Block: 2, CompletedErases: 1, Stale: []bool{false, true, false, false, false, false, false, false}},
	}
	wantLast := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 4, Logical: 1, Physical: 3}}
	if err != nil || !got.HasLast || !reflect.DeepEqual(got.Last, wantLast) || !reflect.DeepEqual(got.SuffixIntents, wantIntents) {
		t.Fatalf("mounted evidence hasLast=%t last=%#v intents=%#v err=%v", got.HasLast, got.Last, got.SuffixIntents, err)
	}
	cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(got.Last)
	if err != nil {
		t.Fatal(err)
	}
	if sequence, ok := cursor.LastSequence(); !ok || sequence != 4 {
		t.Fatalf("last mixed sequence=%d/%t", sequence, ok)
	}
	got.SuffixIntents[0].Stale[0] = false
	if !got.SuffixIntents[1].Stale[1] || got.Last.Mapping.Sequence != 4 {
		t.Fatalf("suffix intent slices or final observation alias: %#v", got)
	}
}

func TestCheckpointLastSurvivesExactSuffixRetryButIsNotANewSuffixIntent(t *testing.T) {
	layout := fixtureLayout(t)
	last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 2, Stale: []bool{true, false, false, false, false, false, false, false}}}
	frame, err := ftlcheckpointrecord.Encode(ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: 4, HasLast: true, Last: last})
	if err != nil {
		t.Fatal(err)
	}
	selected := makeBankFrame(t, layout, ftlcheckpointlayout.BankB, 9, frame, map[int]nandpageprogramcuts.PageState{0: intentPage(t, 1)})
	other := makeBank(t, layout, ftlcheckpointlayout.BankA, 8, nil)
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := other.media[slot]; ok {
			return page, nil
		}
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	if err != nil || !got.HasLast || !reflect.DeepEqual(got.Last, last) || len(got.SuffixIntents) != 0 {
		t.Fatalf("exact retry evidence hasLast=%t last=%#v intents=%#v err=%v", got.HasLast, got.Last, got.SuffixIntents, err)
	}
	cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(got.Last)
	if err != nil {
		t.Fatal(err)
	}
	if sequence, ok := cursor.LastSequence(); !ok || sequence != 1 {
		t.Fatalf("last retry sequence=%d/%t", sequence, ok)
	}
}

func TestEmptyCheckpointAndSuffixHaveNoLastEvidence(t *testing.T) {
	layout := fixtureLayout(t)
	selected := makeBank(t, layout, ftlcheckpointlayout.BankA, 2, nil)
	other := makeBank(t, layout, ftlcheckpointlayout.BankB, 1, nil)
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		if page, ok := other.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	if err != nil || got.HasLast || !reflect.DeepEqual(got.Last, ftlmetadatarecordslot.Observation{}) || got.SuffixIntents != nil {
		t.Fatalf("empty evidence=%#v err=%v", got, err)
	}
}

func TestLastAndSuffixIntentMasksAreDetachedFromEachOtherAndReader(t *testing.T) {
	layout := fixtureLayout(t)
	selected := makeBank(t, layout, ftlcheckpointlayout.BankA, 4, map[int]nandpageprogramcuts.PageState{0: intentPage(t, 1)})
	other := makeBank(t, layout, ftlcheckpointlayout.BankB, 3, nil)
	var reused []byte
	read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		page := selected.media[slot]
		if page.Bytes == nil {
			page = other.media[slot]
		}
		if page.Bytes == nil {
			page = erasedPage()
		}
		if cap(reused) < len(page.Bytes) {
			reused = make([]byte, len(page.Bytes))
		}
		reused = reused[:len(page.Bytes)]
		copy(reused, page.Bytes)
		page.Bytes = reused
		return page, nil
	}
	first, err := Mount(layout, read)
	if err != nil {
		t.Fatal(err)
	}
	second, err := Mount(layout, read)
	if err != nil {
		t.Fatal(err)
	}
	for i := range reused {
		reused[i] = 0
	}
	first.Last.EraseIntent.Stale[0] = false
	if !first.SuffixIntents[0].Stale[0] || !second.Last.EraseIntent.Stale[0] || !second.SuffixIntents[0].Stale[0] {
		t.Fatalf("owned masks alias: first=%#v second=%#v", first, second)
	}
}

func TestCleanExactRetryIsNotCountedAgainControl(t *testing.T) {
	layout := fixtureLayout(t)
	last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 2, Stale: []bool{true, false, false, false, false, false, false, false}}}
	frame, err := ftlcheckpointrecord.Encode(ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: 4, HasLast: true, Last: last})
	if err != nil {
		t.Fatal(err)
	}
	selected := makeBankFrame(t, layout, ftlcheckpointlayout.BankA, 4, frame, map[int]nandpageprogramcuts.PageState{0: intentPage(t, 1)})
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	if err != nil || len(got.SuffixIntents) != 0 {
		t.Fatalf("exact retry must not be counted twice: intents=%#v err=%v", got.SuffixIntents, err)
	}
}

func TestCleanIntentAfterMappingControl(t *testing.T) {
	layout := fixtureLayout(t)
	selected := makeBank(t, layout, ftlcheckpointlayout.BankA, 4, map[int]nandpageprogramcuts.PageState{
		0: intentPage(t, 1),
		1: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 2, Logical: 0, Physical: 2}),
	})
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	if err != nil || len(got.SuffixIntents) != 1 || got.SuffixIntents[0].Sequence != 1 || got.Last.Family != ftlmetadatarecordslot.Mapping {
		t.Fatalf("intent after later mapping was dropped: %#v err=%v", got, err)
	}
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53)}
}

func TestCleanAcceptedMappingProjectionControl(t *testing.T) {
	layout := fixtureLayout(t)
	frame := emptyRecordFrame(t)
	reserveA, err := layout.Reserve(ftlcheckpointlayout.BankA, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	reserveB, err := layout.Reserve(ftlcheckpointlayout.BankB, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	rows := []nandpageprogramcuts.PageState{
		mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
		mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 2, Logical: 0, Physical: 2, PriorPublication: 1}),
		mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 0, Physical: 3}),
		intentPage(t, 4),
		intentPage(t, 4), // Exact retry consumes a suffix page without advancing the cursor.
	}
	selected := makeBank(t, layout, ftlcheckpointlayout.BankB, 2, nil)
	other := makeBank(t, layout, ftlcheckpointlayout.BankA, 1, nil)
	for i := range rows {
		selected.media[selected.reservation.Suffix[i]] = rows[i]
	}
	selected.media[selected.reservation.Suffix[5]] = erasedPage()
	var trace []ftlcheckpointlayout.Slot
	boom := errors.New("nonselected suffix must stay unread")
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		if slot == other.reservation.Suffix[0] {
			return nandpageprogramcuts.PageState{}, boom
		}
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		if page, ok := other.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	if err != nil {
		t.Fatalf("mount must not read the nonselected suffix: %v", err)
	}
	wantTrace := []ftlcheckpointlayout.Slot{reserveA.Fragments[0], reserveA.Authority, reserveB.Fragments[0], reserveB.Authority}
	wantTrace = append(wantTrace, selected.reservation.Suffix...)
	if !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("read trace=%v want=%v", trace, wantTrace)
	}
	wantOwners := []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 3, PublicationSequence: 3}}
	if got.Authority.Bank != uint8(ftlcheckpointlayout.BankB) || got.Authority.Generation != 2 || got.LogicalPages != 2 || got.PhysicalPages != 4 || len(got.Owners) != 1 || !reflect.DeepEqual(got.Owners, wantOwners) || got.Next != selected.reservation.Suffix[5] || !got.HasNext {
		t.Fatalf("mounted state=%#v", got)
	}
	sequence, ok := got.Cursor.LastSequence()
	if !ok || sequence != 4 {
		t.Fatalf("mixed cursor=%d/%t, want 4/true", sequence, ok)
	}
}

func TestSelectedSuffixOwnerRefusalPreservesLowerErrorAndZero(t *testing.T) {
	layout := fixtureLayout(t)
	last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 2, Stale: []bool{true, false, false, false, false, false, false, false}}}
	frame, err := ftlcheckpointrecord.Encode(ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: 4, HasLast: true, Last: last})
	if err != nil {
		t.Fatal(err)
	}
	selected := makeBankFrame(t, layout, ftlcheckpointlayout.BankA, 9, frame, nil)
	selected.media[selected.reservation.Suffix[0]] = mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 2, Logical: 0, Physical: 2, PriorPublication: 1})
	other := makeBank(t, layout, ftlcheckpointlayout.BankB, 1, nil)
	for _, slot := range other.reservation.Suffix {
		other.media[slot] = erasedPage()
	}
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		if page, ok := other.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	if !reflect.DeepEqual(got, State{}) || err != ftlmappingreplayowners.ErrHistoryConflict {
		t.Fatalf("invalid owner transition: %#v %v", got, err)
	}
}

func TestExactCheckpointBoundaryRetryIsConsumedBeforeMappingProjection(t *testing.T) {
	layout := fixtureLayout(t)
	last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}}
	frame, err := ftlcheckpointrecord.Encode(ftlcheckpointrecord.Record{
		LogicalPages: 2, PhysicalPages: 4, HasLast: true, Last: last,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 2, PublicationSequence: 1}},
	})
	if err != nil {
		t.Fatal(err)
	}
	duplicate := mappingPage(t, last.Mapping)
	second := mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 2, Logical: 1, Physical: 3})
	selected := makeBankFrame(t, layout, ftlcheckpointlayout.BankA, 4, frame, map[int]nandpageprogramcuts.PageState{0: duplicate, 1: second})
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	want := []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 2, PublicationSequence: 1}, {Logical: 1, Physical: 3, PublicationSequence: 2}}
	if err != nil || !reflect.DeepEqual(got.Owners, want) || got.Next != selected.reservation.Suffix[2] || !got.HasNext {
		t.Fatalf("checkpoint retry mount=%#v err=%v", got, err)
	}
	if sequence, ok := got.Cursor.LastSequence(); !ok || sequence != 2 {
		t.Fatalf("cursor=%d/%t, want 2/true", sequence, ok)
	}
}

func TestReadFailureAtEverySelectedCoordinateIsExactAndAtomic(t *testing.T) {
	layout := fixtureLayout(t)
	frame := emptyRecordFrame(t)
	other := makeBank(t, layout, ftlcheckpointlayout.BankA, 1, nil)
	selected := makeBank(t, layout, ftlcheckpointlayout.BankB, 2, nil)
	var expected []ftlcheckpointlayout.Slot
	for range []bankFixture{other, selected} {
		reserved, err := layout.Reserve(ftlcheckpointlayout.Bank(len(expected)/2), int64(len(frame)), 0)
		if err != nil {
			t.Fatal(err)
		}
		expected = append(expected, reserved.Fragments[0], reserved.Authority)
	}
	expected = append(expected, selected.reservation.Suffix...)
	for failureIndex := range expected {
		t.Run(fmt.Sprintf("read-%d", failureIndex), func(t *testing.T) {
			boom := errors.New("exact selected read error")
			calls := 0
			got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				at := calls
				calls++
				if at == failureIndex {
					return nandpageprogramcuts.PageState{}, boom
				}
				if page, ok := other.media[slot]; ok {
					return page, nil
				}
				if page, ok := selected.media[slot]; ok {
					return page, nil
				}
				return erasedPage(), nil
			})
			if !reflect.DeepEqual(got, State{}) || err != boom || calls != failureIndex+1 {
				t.Fatalf("read %d => %#v/%v calls=%d", failureIndex, got, err, calls)
			}
		})
	}
}

func TestNoCheckpointAndSelectedBankReadFailure(t *testing.T) {
	layout := fixtureLayout(t)
	var reads []ftlcheckpointlayout.Slot
	got, err := Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads = append(reads, slot)
		return erasedPage(), nil
	})
	if !reflect.DeepEqual(got, State{}) || err == nil || len(reads) != 2 {
		t.Fatalf("empty banks=%#v err=%v reads=%v", got, err, reads)
	}
	selected := makeBank(t, layout, ftlcheckpointlayout.BankA, 1, nil)
	failure := errors.New("selected suffix read failure")
	readCount := 0
	got, err = Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		readCount++
		if slot == selected.reservation.Suffix[1] {
			return nandpageprogramcuts.PageState{}, failure
		}
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	})
	if !reflect.DeepEqual(got, State{}) || err != failure {
		t.Fatalf("read failure=%#v %v reads=%d", got, err, readCount)
	}
}

func FuzzMountSuffixChoice(f *testing.F) {
	f.Add(byte(0), byte(0))
	f.Add(byte(1), byte(2))
	f.Add(byte(2), byte(1))
	f.Add(byte(3), byte(0))
	f.Fuzz(func(t *testing.T, first, second byte) {
		layout := fixtureLayout(t)
		selected := makeBank(t, layout, ftlcheckpointlayout.BankB, 2, nil)
		other := makeBank(t, layout, ftlcheckpointlayout.BankA, 1, nil)
		states := []nandpageprogramcuts.PageState{erasedPage(), committedMappingPage(t, uint64(first%3+1)), spentPage(t)}
		selected.media[selected.reservation.Suffix[0]] = states[first%byte(len(states))]
		selected.media[selected.reservation.Suffix[1]] = states[second%byte(len(states))]
		_, _ = Mount(layout, func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			if page, ok := selected.media[slot]; ok {
				return page, nil
			}
			if page, ok := other.media[slot]; ok {
				return page, nil
			}
			return erasedPage(), nil
		})
	})
}

func committedMappingPage(t testing.TB, sequence uint64) nandpageprogramcuts.PageState {
	t.Helper()
	return mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: 0, Physical: int64(sequence)})
}

func spentPage(t testing.TB) nandpageprogramcuts.PageState {
	t.Helper()
	cut, err := nandpageprogramcuts.Apply(53, erasedPage(), bytes.Repeat([]byte{0xff}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil {
		t.Fatal(err)
	}
	return cut.State
}
