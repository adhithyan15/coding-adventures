package ftlcheckpointbankmount

import (
	"encoding/binary"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-selection"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func makeSuccessorBank(t testing.TB, layout ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation, predecessorGeneration, predecessorErases uint64, suffix map[int]nandpageprogramcuts.PageState) bankFixture {
	t.Helper()
	frame := emptyRecordFrame(t)
	fixture := makeBankFrame(t, layout, bank, generation, frame, suffix)
	reservation, err := layout.Reserve(bank, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	checksum := binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:])
	authority := ftlcheckpointbankauthority.Record{
		Bank: uint8(bank), Generation: generation, CheckpointLength: uint32(len(frame)), CheckpointChecksum: checksum,
	}
	slot, err := ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
		Authority: authority, PredecessorGeneration: predecessorGeneration, PredecessorLeadErases: predecessorErases,
	})
	if err != nil {
		t.Fatal(err)
	}
	page, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	fixture.media[reservation.Authority] = page.State
	return fixture
}

func physicalBlockFromFixture(t testing.TB, layout ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, fixture bankFixture) (int64, nandblockerasecuts.Block) {
	t.Helper()
	frameBytes := int64(len(emptyRecordFrame(t)))
	capacity, err := layout.SuffixCapacity(bank, frameBytes)
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := layout.Reserve(bank, frameBytes, capacity)
	if err != nil {
		t.Fatal(err)
	}
	blockIndex := reservation.Fragments[0].Block
	block := nandblockerasecuts.Block{Pages: make([]nandblockerasecuts.Page, 8)}
	for pageIndex := range block.Pages {
		block.Pages[pageIndex] = nandblockerasecuts.Page{Bytes: append([]byte(nil), erasedPage().Bytes...)}
	}
	coordinates := append([]ftlcheckpointlayout.Slot(nil), reservation.Fragments...)
	coordinates = append(coordinates, reservation.Authority)
	coordinates = append(coordinates, reservation.Suffix...)
	for _, coordinate := range coordinates {
		page, ok := fixture.media[coordinate]
		if !ok {
			t.Fatalf("fixture omitted physical slot %#v", coordinate)
		}
		block.Pages[int(coordinate.Page)] = nandblockerasecuts.Page{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	}
	return blockIndex, block
}

type versionedMediaView struct {
	blocks           map[int64]nandblockerasecuts.Block
	profile          nandinservicereadfaults.Profile
	reads            []ftlcheckpointlayout.Slot
	observed         []ftlcheckpointlayout.Slot
	observeReadCount int
	observedErr      error
}

func newVersionedMediaView(t testing.TB, blocks map[int64]nandblockerasecuts.Block) *versionedMediaView {
	t.Helper()
	profile, err := nandinservicereadfaults.New(4, 8)
	if err != nil {
		t.Fatal(err)
	}
	return &versionedMediaView{blocks: blocks, profile: profile}
}

func (view *versionedMediaView) read(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
	view.reads = append(view.reads, slot)
	block, ok := view.blocks[slot.Block]
	if !ok {
		return erasedPage(), nil
	}
	raw, err := ftlmetadataslotreader.ObserveRawSlot(block, view.profile, int64(slot.Block), slot.Page)
	if err != nil {
		return nandpageprogramcuts.PageState{}, err
	}
	return nandpageprogramcuts.PageState{Bytes: raw.Bytes[:], Programmed: raw.Programmed}, nil
}

func (view *versionedMediaView) observe(expected ftlcheckpointlayout.Slot) ftlcheckpointbankselection.ObserveLeadErase {
	return func(slot ftlcheckpointlayout.Slot) (ftlcheckpointbankselection.LeadEraseObservation, error) {
		view.observed = append(view.observed, slot)
		view.observeReadCount = len(view.reads)
		if slot != expected {
			return ftlcheckpointbankselection.LeadEraseObservation{}, errors.New("unexpected lead erase coordinate")
		}
		block, ok := view.blocks[slot.Block]
		if !ok {
			return ftlcheckpointbankselection.LeadEraseObservation{}, errors.New("lead block is absent")
		}
		return ftlcheckpointbankselection.LeadEraseObservation{CompletedErases: block.CompletedErases, IncompleteErase: block.IncompleteErase}, view.observedErr
	}
}

func TestCleanVersionedMountDoesNotScanPredecessorControl(t *testing.T) {
	layout := fixtureLayout(t)
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		selectedBank := ftlcheckpointlayout.BankA
		if oldBank == ftlcheckpointlayout.BankA {
			selectedBank = ftlcheckpointlayout.BankB
		}
		for prefix := 0; prefix < 8; prefix++ {
			t.Run(fmt.Sprintf("%s/prefix%d", bankName(oldBank), prefix), func(t *testing.T) {
				old := makeBank(t, layout, oldBank, 7, nil)
				suffix := map[int]nandpageprogramcuts.PageState{
					0: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
					1: intentPageWithGeneration(t, 2, 1, []bool{false, true, false, false, false, false, false, false}),
					2: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 1, Physical: 3}),
				}
				selected := makeSuccessorBank(t, layout, selectedBank, 8, 7, 0, suffix)
				oldBlockIndex, oldBlock := physicalBlockFromFixture(t, layout, oldBank, old)
				cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 255, oldBlock,
					nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
				if err != nil {
					t.Fatal(err)
				}
				selectedBlockIndex, selectedBlock := physicalBlockFromFixture(t, layout, selectedBank, selected)
				view := newVersionedMediaView(t, map[int64]nandblockerasecuts.Block{
					oldBlockIndex: cut.Block, selectedBlockIndex: selectedBlock,
				})
				leadReservation, err := layout.Reserve(oldBank, int64(len(emptyRecordFrame(t))), 0)
				if err != nil {
					t.Fatal(err)
				}
				lead := leadReservation.Fragments[0]
				mounted, err := MountVersioned(layout, view.read, view.observe(lead))
				if err != nil {
					t.Fatalf("predecessor bank was scanned during mount: %#v, %v", mounted, err)
				}
				predecessorReads := 0
				for _, slot := range view.reads {
					if slot.Block == oldBlockIndex {
						predecessorReads++
					}
				}
				if predecessorReads != 1 {
					t.Fatalf("predecessor bank was scanned: read count %d, trace %#v", predecessorReads, view.reads)
				}
				if mounted.PredecessorGeneration != 7 || mounted.PredecessorLeadErases != 0 || mounted.Authority.Generation != 8 {
					t.Fatalf("selected authority evidence = %#v", mounted)
				}
				wantOwners := []ftlmappingreplayowners.Owner{
					{Logical: 0, Physical: 2, PublicationSequence: 1},
					{Logical: 1, Physical: 3, PublicationSequence: 3},
				}
				if !reflect.DeepEqual(mounted.Owners, wantOwners) {
					t.Fatalf("owners = %#v, want %#v", mounted.Owners, wantOwners)
				}
				if len(mounted.SuffixIntents) != 1 || mounted.SuffixIntents[0].Sequence != 2 || !mounted.SuffixIntents[0].Stale[1] {
					t.Fatalf("suffix intents = %#v", mounted.SuffixIntents)
				}
				if !mounted.HasLast || mounted.Last.Family != ftlmetadatarecordslot.Mapping || mounted.Last.Mapping.Sequence != 3 {
					t.Fatalf("last accepted suffix = %#v", mounted.Last)
				}
				suffixCapacity, err := layout.SuffixCapacity(selectedBank, int64(len(emptyRecordFrame(t))))
				if err != nil {
					t.Fatal(err)
				}
				selectedReservation, err := layout.Reserve(selectedBank, int64(len(emptyRecordFrame(t))), suffixCapacity)
				if err != nil {
					t.Fatal(err)
				}
				if !mounted.HasNext || mounted.Next != selectedReservation.Suffix[3] {
					t.Fatalf("next slot = %#v/%t, want %#v", mounted.Next, mounted.HasNext, selectedReservation.Suffix[3])
				}
				if !reflect.DeepEqual(view.observed, []ftlcheckpointlayout.Slot{lead}) {
					t.Fatalf("observed lead slots = %#v", view.observed)
				}
				if view.observeReadCount < 1 || len(view.reads) < view.observeReadCount+len(selectedReservation.Suffix) {
					t.Fatalf("missing complete selection/suffix trace: %#v", view.reads)
				}
				suffixReads := view.reads[len(view.reads)-len(selectedReservation.Suffix):]
				if !reflect.DeepEqual(suffixReads, selectedReservation.Suffix) {
					t.Fatalf("suffix read order = %#v, want %#v", suffixReads, selectedReservation.Suffix)
				}
				if cut.Block.CompletedErases != 0 || !cut.Block.IncompleteErase {
					t.Fatal("fixture did not retain the actual incomplete physical block")
				}
			})
		}
	}

}

// bankName keeps the two physical orientations readable in subtest names.
func bankName(bank ftlcheckpointlayout.Bank) string {
	if bank == ftlcheckpointlayout.BankA {
		return "A"
	}
	return "B"
}

func TestMountVersionedCompleteLostAckKeepsV2BindingWithoutObservation(t *testing.T) {
	layout := fixtureLayout(t)
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		selectedBank := ftlcheckpointlayout.BankA
		if oldBank == ftlcheckpointlayout.BankA {
			selectedBank = ftlcheckpointlayout.BankB
		}
		old := makeBank(t, layout, oldBank, 7, nil)
		selected := makeSuccessorBank(t, layout, selectedBank, 8, 7, 1, map[int]nandpageprogramcuts.PageState{
			0: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
			1: intentPage(t, 2),
		})
		oldBlockIndex, oldBlock := physicalBlockFromFixture(t, layout, oldBank, old)
		cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 255, oldBlock, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterMedia})
		if err != nil {
			t.Fatal(err)
		}
		selectedBlockIndex, selectedBlock := physicalBlockFromFixture(t, layout, selectedBank, selected)
		view := newVersionedMediaView(t, map[int64]nandblockerasecuts.Block{oldBlockIndex: cut.Block, selectedBlockIndex: selectedBlock})
		leadReservation, _ := layout.Reserve(oldBank, int64(len(emptyRecordFrame(t))), 0)
		mounted, err := MountVersioned(layout, view.read, view.observe(leadReservation.Fragments[0]))
		if err != nil || mounted.Authority.Generation != 8 || mounted.PredecessorGeneration != 7 || mounted.PredecessorLeadErases != 1 {
			t.Fatalf("lost-ack MountVersioned = %#v, %v", mounted, err)
		}
		if len(mounted.Owners) != 1 || mounted.Owners[0].Logical != 0 || mounted.Owners[0].PublicationSequence != 1 || len(mounted.SuffixIntents) != 1 || mounted.SuffixIntents[0].Sequence != 2 {
			t.Fatalf("lost-ack mixed suffix was not replayed: %#v", mounted)
		}
		if len(view.observed) != 0 {
			t.Fatalf("completed erase unexpectedly observed: %#v", view.observed)
		}
	}
}

func TestMountVersionedMatchesV1MountAndZeroPredecessor(t *testing.T) {
	layout := fixtureLayout(t)
	selected := makeBank(t, layout, ftlcheckpointlayout.BankA, 5, map[int]nandpageprogramcuts.PageState{
		0: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
	})
	other := makeBank(t, layout, ftlcheckpointlayout.BankB, 4, nil)
	read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if page, ok := selected.media[slot]; ok {
			return page, nil
		}
		if page, ok := other.media[slot]; ok {
			return page, nil
		}
		return erasedPage(), nil
	}
	legacy, err := Mount(layout, read)
	if err != nil {
		t.Fatal(err)
	}
	observed := 0
	versioned, err := MountVersioned(layout, read, func(ftlcheckpointlayout.Slot) (ftlcheckpointbankselection.LeadEraseObservation, error) {
		observed++
		return ftlcheckpointbankselection.LeadEraseObservation{}, nil
	})
	if err != nil || observed != 0 || !reflect.DeepEqual(versioned.State, legacy) || versioned.PredecessorGeneration != 0 || versioned.PredecessorLeadErases != 0 {
		t.Fatalf("v1 parity = %#v, legacy %#v, observations %d, err %v", versioned, legacy, observed, err)
	}
}

func TestMountVersionedReturnsZeroBeforeSuffixWhenSelectionRefuses(t *testing.T) {
	layout := fixtureLayout(t)
	old := makeBank(t, layout, ftlcheckpointlayout.BankA, 7, nil)
	selected := makeSuccessorBank(t, layout, ftlcheckpointlayout.BankB, 8, 7, 0, map[int]nandpageprogramcuts.PageState{
		0: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
	})
	oldBlockIndex, oldBlock := physicalBlockFromFixture(t, layout, ftlcheckpointlayout.BankA, old)
	cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 255, oldBlock, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	selectedBlockIndex, selectedBlock := physicalBlockFromFixture(t, layout, ftlcheckpointlayout.BankB, selected)
	view := newVersionedMediaView(t, map[int64]nandblockerasecuts.Block{oldBlockIndex: cut.Block, selectedBlockIndex: selectedBlock})
	leadReservation, _ := layout.Reserve(ftlcheckpointlayout.BankA, int64(len(emptyRecordFrame(t))), 0)
	view.observedErr = errors.New("observation failed")
	got, err := MountVersioned(layout, view.read, view.observe(leadReservation.Fragments[0]))
	var zero VersionedState
	if err == nil || !errors.Is(err, ftlmetadataslotreader.ErrIncompleteErase) || !reflect.DeepEqual(got, zero) {
		t.Fatalf("selection refusal = %#v, %v", got, err)
	}
	for _, slot := range view.reads {
		if slot.Block == selectedBlockIndex && slot.Page >= selected.reservation.Suffix[0].Page {
			t.Fatalf("suffix was read after selection refusal: %#v", view.reads)
		}
	}
}

func TestCleanVersionedMountNoPartialOnSuffixFaultControl(t *testing.T) {
	layout := fixtureLayout(t)
	old := makeBank(t, layout, ftlcheckpointlayout.BankA, 7, nil)
	selected := makeSuccessorBank(t, layout, ftlcheckpointlayout.BankB, 8, 7, 0, map[int]nandpageprogramcuts.PageState{
		0: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
		1: intentPage(t, 2),
	})
	oldBlockIndex, oldBlock := physicalBlockFromFixture(t, layout, ftlcheckpointlayout.BankA, old)
	cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 255, oldBlock, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 2})
	if err != nil {
		t.Fatal(err)
	}
	selectedBlockIndex, selectedBlock := physicalBlockFromFixture(t, layout, ftlcheckpointlayout.BankB, selected)
	view := newVersionedMediaView(t, map[int64]nandblockerasecuts.Block{oldBlockIndex: cut.Block, selectedBlockIndex: selectedBlock})
	leadReservation, _ := layout.Reserve(ftlcheckpointlayout.BankA, int64(len(emptyRecordFrame(t))), 0)
	selectedReservation := selected.reservation
	fault := errors.New("selected suffix read fault")
	read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot == selectedReservation.Suffix[1] {
			view.reads = append(view.reads, slot)
			return nandpageprogramcuts.PageState{}, fault
		}
		return view.read(slot)
	}
	got, err := MountVersioned(layout, read, view.observe(leadReservation.Fragments[0]))
	var zero VersionedState
	if !errors.Is(err, fault) || !reflect.DeepEqual(got, zero) {
		t.Fatalf("suffix fault = %#v, %v", got, err)
	}
	lastReads := view.reads[len(view.reads)-2:]
	if !reflect.DeepEqual(lastReads, selectedReservation.Suffix[:2]) || len(view.observed) != 1 {
		t.Fatalf("suffix fault read order = %#v observed %#v", view.reads, view.observed)
	}
}

func TestMountVersionedDetachesReusedReaderBuffer(t *testing.T) {
	layout := fixtureLayout(t)
	old := makeBank(t, layout, ftlcheckpointlayout.BankA, 7, nil)
	selected := makeSuccessorBank(t, layout, ftlcheckpointlayout.BankB, 8, 7, 0, map[int]nandpageprogramcuts.PageState{
		0: mappingPage(t, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
		1: intentPage(t, 2),
	})
	oldBlockIndex, oldBlock := physicalBlockFromFixture(t, layout, ftlcheckpointlayout.BankA, old)
	cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 255, oldBlock,
		nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 3})
	if err != nil {
		t.Fatal(err)
	}
	selectedBlockIndex, selectedBlock := physicalBlockFromFixture(t, layout, ftlcheckpointlayout.BankB, selected)
	view := newVersionedMediaView(t, map[int64]nandblockerasecuts.Block{oldBlockIndex: cut.Block, selectedBlockIndex: selectedBlock})
	leadReservation, _ := layout.Reserve(ftlcheckpointlayout.BankA, int64(len(emptyRecordFrame(t))), 0)
	var reused []byte
	read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		page, err := view.read(slot)
		if err != nil {
			return page, err
		}
		if cap(reused) < len(page.Bytes) {
			reused = make([]byte, len(page.Bytes))
		}
		reused = reused[:len(page.Bytes)]
		copy(reused, page.Bytes)
		page.Bytes = reused
		return page, nil
	}
	got, err := MountVersioned(layout, read, view.observe(leadReservation.Fragments[0]))
	if err != nil {
		t.Fatalf("MountVersioned = %#v, %v", got, err)
	}
	for index := range reused {
		reused[index] = 0
	}
	if got.Last.Mapping.Sequence != 0 || got.Last.Family != ftlmetadatarecordslot.EraseIntent || got.Last.EraseIntent.Sequence != 2 || len(got.SuffixIntents) != 1 || got.SuffixIntents[0].Sequence != 2 || got.SuffixIntents[0].Stale[0] != true {
		t.Fatalf("mount result aliases reused reader storage: %#v", got)
	}
}

func FuzzMountVersioned(f *testing.F) {
	for _, seed := range []struct {
		oldBank         bool
		prefix          uint8
		wear            uint8
		observerFailure bool
		suffixFailure   bool
	}{
		{false, 0, 0, false, false},
		{true, 7, 0, false, false},
		{false, 3, 1, false, false},
		{true, 4, 0, true, false},
		{false, 2, 0, false, true},
	} {
		f.Add(seed.oldBank, seed.prefix, seed.wear, seed.observerFailure, seed.suffixFailure)
	}
	layout := fixtureLayout(f)
	frames := [2]bankFixture{}
	oldBlocks := [2]nandblockerasecuts.Block{}
	oldIndexes := [2]int64{}
	selectedBlocks := [2]nandblockerasecuts.Block{}
	selectedIndexes := [2]int64{}
	leadSlots := [2]ftlcheckpointlayout.Slot{}
	for index, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		selectedBank := ftlcheckpointlayout.BankA
		if oldBank == ftlcheckpointlayout.BankA {
			selectedBank = ftlcheckpointlayout.BankB
		}
		old := makeBank(f, layout, oldBank, 7, nil)
		selected := makeSuccessorBank(f, layout, selectedBank, 8, 7, 0, map[int]nandpageprogramcuts.PageState{
			0: mappingPage(f, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}),
			1: intentPage(f, 2),
		})
		oldIndexes[index], oldBlocks[index] = physicalBlockFromFixture(f, layout, oldBank, old)
		selectedIndexes[index], selectedBlocks[index] = physicalBlockFromFixture(f, layout, selectedBank, selected)
		leadReservation, err := layout.Reserve(oldBank, int64(len(emptyRecordFrame(f))), 0)
		if err != nil {
			f.Fatal(err)
		}
		leadSlots[index] = leadReservation.Fragments[0]
		frames[index] = selected
	}
	f.Fuzz(func(t *testing.T, oldBankB bool, prefixByte, wearByte uint8, observerFailure, suffixFailure bool) {
		index := 0
		if oldBankB {
			index = 1
		}
		wear := uint64(wearByte) % 255
		cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 255, oldBlocks[index],
			nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int(prefixByte) % 8})
		if err != nil {
			t.Fatal(err)
		}
		cut.Block.CompletedErases = wear
		blocks := map[int64]nandblockerasecuts.Block{
			oldIndexes[index]: cut.Block, selectedIndexes[index]: selectedBlocks[index],
		}
		view := newVersionedMediaView(t, blocks)
		selectedReservation := frames[index].reservation
		fault := errors.New("fuzz selected suffix fault")
		read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			if suffixFailure && slot == selectedReservation.Suffix[1] {
				view.reads = append(view.reads, slot)
				return nandpageprogramcuts.PageState{}, fault
			}
			return view.read(slot)
		}
		observeErr := errors.New("fuzz observer fault")
		observe := view.observe(leadSlots[index])
		if observerFailure {
			observe = func(slot ftlcheckpointlayout.Slot) (ftlcheckpointbankselection.LeadEraseObservation, error) {
				view.observed = append(view.observed, slot)
				view.observeReadCount = len(view.reads)
				return ftlcheckpointbankselection.LeadEraseObservation{CompletedErases: cut.Block.CompletedErases, IncompleteErase: true}, observeErr
			}
		}
		got, gotErr := MountVersioned(layout, read, observe)
		var zero VersionedState
		if observerFailure {
			if !errors.Is(gotErr, ftlmetadataslotreader.ErrIncompleteErase) || !reflect.DeepEqual(got, zero) || len(view.reads) != view.observeReadCount {
				t.Fatalf("observer failure = %#v %v reads=%#v", got, gotErr, view.reads)
			}
			return
		}
		if wear != 0 {
			if !errors.Is(gotErr, ftlmetadataslotreader.ErrIncompleteErase) || !reflect.DeepEqual(got, zero) || len(view.reads) != view.observeReadCount {
				t.Fatalf("wear mismatch = %#v %v", got, gotErr)
			}
			return
		}
		if suffixFailure {
			if !errors.Is(gotErr, fault) || !reflect.DeepEqual(got, zero) {
				t.Fatalf("suffix failure = %#v %v", got, gotErr)
			}
			return
		}
		if gotErr != nil || got.PredecessorGeneration != 7 || got.PredecessorLeadErases != 0 || len(got.SuffixIntents) != 1 || got.SuffixIntents[0].Sequence != 2 {
			t.Fatalf("successful mount = %#v %v", got, gotErr)
		}
	})
}
