package ftlcheckpointprotectedsuccessor

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointbankmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-mount"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointbankpublish "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publish"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlcheckpointbankreplacement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-replacement"
	ftlcheckpointbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-selection"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatadevice "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	testBlocks        = int64(8)
	testPagesPerBlock = int64(8)
	testLogicalPages  = int64(8)
	testPhysicalPages = testBlocks * testPagesPerBlock
)

var errInjected = errors.New("injected lower program failure")

type fixture struct {
	device        ftlnandrelocation.Device
	media         ftlnandrelocation.MediaObservation
	metadata      ftlmetadatalayout.Layout
	ledger        ftlallocationretirement.Ledger
	profile       nandinservicereadfaults.Profile
	area          ftlcheckpointlayout.Layout
	bankA         []int64
	bankB         []int64
	pagesPerBlock int64
	physicalPages int64
}

func newFixture(t testing.TB, oldBank ftlcheckpointlayout.Bank) fixture {
	return newFixtureWithLeadWear(t, oldBank, 0)
}

func newFixtureWithLeadWear(t testing.TB, oldBank ftlcheckpointlayout.Bank, leadWear int) fixture {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(testLogicalPages, testPhysicalPages, 53, testPagesPerBlock, 8)
	if err != nil {
		t.Fatal(err)
	}
	metadata, err := ftlmetadatalayout.New(testBlocks, testPagesPerBlock, []int64{0, 1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(testPhysicalPages, testPagesPerBlock, nil)
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(int(testBlocks), int(testPagesPerBlock))
	if err != nil {
		t.Fatal(err)
	}
	bankA, bankB := []int64{0, 2}, []int64{1, 3}
	oldLead := bankA[0]
	if oldBank == ftlcheckpointlayout.BankB {
		oldLead = bankB[0]
	}
	for count := 0; count < leadWear; count++ {
		device, _, err = device.ProgramUnownedPage(oldLead, 0, erasedPayload(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatalf("seed old lead stale page: %v", err)
		}
		device, _, err = device.EraseBlock(oldLead, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		if err != nil {
			t.Fatalf("seed old lead wear: %v", err)
		}
	}
	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	snapshot := emptySnapshot()
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	read := readCaptured(media, profile)
	_, err = ftlcheckpointbankpublish.Publish(area, oldBank, 1, snapshot, 0, read,
		func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
			next, receipt, programErr := ftlmetadatadevice.ProgramCheckpointSlot(device, metadata, ledger, profile, slot.Block, slot.Page, payload, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
			device = next
			return receipt.Acknowledged, programErr
		})
	if err != nil {
		t.Fatalf("seed predecessor checkpoint: %v", err)
	}
	media, err = device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return fixture{device: device, media: media, metadata: metadata, ledger: ledger, profile: profile, area: area, bankA: bankA, bankB: bankB, pagesPerBlock: testPagesPerBlock, physicalPages: testPhysicalPages}
}

func emptySnapshot() ftlcheckpointrecord.Record {
	return ftlcheckpointrecord.Record{LogicalPages: testLogicalPages, PhysicalPages: testPhysicalPages}
}

func readCaptured(media ftlnandrelocation.MediaObservation, profile nandinservicereadfaults.Profile) ftlcheckpointbankreader.ReadPage {
	return func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot.Block < 0 || slot.Block >= int64(len(media.Blocks)) {
			return nandpageprogramcuts.PageState{}, nandinservicereadfaults.ErrBlock
		}
		raw, err := ftlmetadataslotreader.ObserveRawSlot(media.Blocks[int(slot.Block)], profile, slot.Block, slot.Page)
		if err != nil {
			return nandpageprogramcuts.PageState{}, err
		}
		return nandpageprogramcuts.PageState{Bytes: raw.Bytes[:], Programmed: raw.Programmed}, nil
	}
}

func erasedPayload() []byte { return bytes.Repeat([]byte{0xff}, 53) }

func observed(t testing.TB, device ftlnandrelocation.Device) ftlnandrelocation.MediaObservation {
	t.Helper()
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return media
}

func TestPublishBothOrientationsAndColdSelectsSuccessor(t *testing.T) {
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(fmt.Sprintf("old-bank-%d", oldBank), func(t *testing.T) {
			f := newFixtureWithLeadWear(t, oldBank, 2)
			before := observed(t, f.device)
			prepared, prepErr := ftlcheckpointbankreplacement.PrepareCapturedSuccessor(before, f.metadata, f.profile, f.bankA, f.bankB)
			if prepErr != nil {
				t.Fatal(prepErr)
			}
			plan, planErr := ftlcheckpointbankpublicationplan.ComposeSuccessor(prepared.Area, prepared.Target, prepared.Generation, prepared.Snapshot, 0,
				ftlcheckpointbankpublicationplan.Predecessor{Generation: prepared.PredecessorGeneration, LeadErases: prepared.PredecessorLeadErases})
			if planErr != nil {
				t.Fatal(planErr)
			}
			latest, result, err := Publish(f.device, f.metadata, f.ledger, f.profile, f.bankA, f.bankB, nil)
			if err != nil {
				t.Fatalf("Publish: %v", err)
			}
			if result.Publication.Attempted == 0 || result.Publication.Attempted != result.Publication.Acknowledged {
				t.Fatalf("publication receipt=%#v", result.Publication)
			}
			if !result.LastProgram.Programmed || !result.LastProgram.Acknowledged {
				t.Fatalf("last lower program=%#v", result.LastProgram)
			}
			after := observed(t, latest)
			oldMedia := selectBankMedia(before, oldBank, f.bankA, f.bankB)
			oldAfter := selectBankMedia(after, oldBank, f.bankA, f.bankB)
			if !reflect.DeepEqual(oldAfter, oldMedia) {
				t.Fatal("publication changed predecessor bank")
			}
			changed := changedBlocks(before, after)
			wantTarget := f.bankA
			if oldBank == ftlcheckpointlayout.BankA {
				wantTarget = f.bankB
			}
			wantChanged := make([]int64, 0, len(plan.Writes))
			for _, write := range plan.Writes {
				if len(wantChanged) == 0 || wantChanged[len(wantChanged)-1] != write.Slot.Block {
					wantChanged = append(wantChanged, write.Slot.Block)
				}
			}
			if !reflect.DeepEqual(changed, wantChanged) {
				t.Fatalf("changed blocks=%v want target write blocks=%v (bank=%v)", changed, wantChanged, wantTarget)
			}
			state, mountErr := mountVersioned(f, latest)
			if mountErr != nil {
				t.Fatalf("cold versioned mount: %v", mountErr)
			}
			if state.Authority.Bank == uint8(oldBank) || state.Authority.Generation != 2 || state.PredecessorGeneration != 1 || state.PredecessorLeadErases != 2 || prepared.PredecessorLeadErases != 2 {
				t.Fatalf("cold selected authority=%#v predecessor=%d lead=%d prepared=%#v", state.Authority, state.PredecessorGeneration, state.PredecessorLeadErases, prepared)
			}
			if !reflect.DeepEqual(before, observed(t, f.device)) {
				t.Fatal("input device changed")
			}
		})
	}
}

func TestPublishEveryNANDCutMatchesIndependentRawImage(t *testing.T) {
	cuts := []ftlnandrelocation.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
	for prefix := 0; prefix < 53; prefix++ {
		cuts = append(cuts, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
	}
	cuts = append(cuts, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		for writeIndex := 0; writeIndex < 2; writeIndex++ {
			for _, cut := range cuts {
				name := fmt.Sprintf("old-%d-write-%d-kind-%d-prefix-%d", oldBank, writeIndex, cut.Kind, cut.PrefixBytes)
				t.Run(name, func(t *testing.T) {
					f := newFixture(t, oldBank)
					prepared, err := ftlcheckpointbankreplacement.PrepareCapturedSuccessor(f.media, f.metadata, f.profile, f.bankA, f.bankB)
					if err != nil {
						t.Fatal(err)
					}
					plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(prepared.Area, prepared.Target, prepared.Generation, prepared.Snapshot, 0,
						ftlcheckpointbankpublicationplan.Predecessor{Generation: prepared.PredecessorGeneration, LeadErases: prepared.PredecessorLeadErases})
					if err != nil {
						t.Fatal(err)
					}
					selected := make(map[ftlcheckpointlayout.Slot]ftlnandrelocation.Cut)
					for index, write := range plan.Writes {
						if index < writeIndex {
							selected[write.Slot] = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
						} else if index == writeIndex {
							selected[write.Slot] = cut
						} else {
							selected[write.Slot] = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
						}
					}
					gotDevice, result, publishErr := Publish(f.device, f.metadata, f.ledger, f.profile, f.bankA, f.bankB,
						func(slot ftlcheckpointlayout.Slot) ftlnandrelocation.Cut { return selected[slot] })
					wantMedia, expectedReceipt, expectedAck, expectedErr := referencePublish(f.media, plan.Writes, writeIndex, cut)
					gotMedia := observed(t, gotDevice)
					if !reflect.DeepEqual(gotMedia, wantMedia) {
						t.Fatalf("raw image mismatch for cut=%+v write=%d", cut, writeIndex)
					}
					if result.Publication.Attempted != expectedReceipt.Attempted || result.Publication.Acknowledged != expectedReceipt.Acknowledged {
						t.Fatalf("publisher receipt=%#v want=%#v", result.Publication, expectedReceipt)
					}
					if publishErr != expectedErr {
						t.Fatalf("publish error=%v want=%v", publishErr, expectedErr)
					}
					lastSlot := plan.Writes[expectedReceipt.Attempted-1].Slot
					lastPhysical := lastSlot.Block*f.pagesPerBlock + lastSlot.Page
					if expectedErr == nil || errors.Is(expectedErr, ftlcheckpointbankpublish.ErrProgramUnacknowledged) {
						expectedAck.Physical = lastPhysical
					}
					if result.LastProgram != expectedAck {
						t.Fatalf("last lower receipt=%#v want=%#v", result.LastProgram, expectedAck)
					}
					state, mountErr := mountVersioned(f, gotDevice)
					wantGeneration := uint64(1)
					if expectedReceipt.Acknowledged == len(plan.Writes) || (expectedReceipt.Attempted == len(plan.Writes) && cut.Kind == nandpageprogramcuts.AfterMedia) {
						wantGeneration = 2
					}
					if mountErr != nil || state.Authority.Generation != wantGeneration {
						t.Fatalf("cold selected generation=%d want=%d state=%#v err=%v", state.Authority.Generation, wantGeneration, state, mountErr)
					}
					if !reflect.DeepEqual(f.media, observed(t, f.device)) {
						t.Fatal("publication mutated input device")
					}
				})
			}
		}
	}
}

func referencePublish(before ftlnandrelocation.MediaObservation, writes []ftlcheckpointbankpublicationplan.Write, stopAt int, stopCut ftlnandrelocation.Cut) (ftlnandrelocation.MediaObservation, ftlcheckpointbankpublish.Receipt, ftlnandrelocation.UnownedProgramReceipt, error) {
	want := cloneMedia(before)
	var receipt ftlcheckpointbankpublish.Receipt
	var last ftlnandrelocation.UnownedProgramReceipt
	for index, write := range writes {
		receipt.Attempted++
		cut := ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
		if index == stopAt {
			cut = stopCut
		}
		page := want.Blocks[int(write.Slot.Block)].Pages[int(write.Slot.Page)]
		programmed, acknowledged, modelErr := referenceProgramPage(&page, write.Payload[:], cut)
		if modelErr != nil {
			return want, receipt, ftlnandrelocation.UnownedProgramReceipt{}, modelErr
		}
		want.Blocks[int(write.Slot.Block)].Pages[int(write.Slot.Page)] = page
		last = ftlnandrelocation.UnownedProgramReceipt{
			Physical:   write.Slot.Block*want.PagesPerBlock + write.Slot.Page,
			Programmed: programmed, Acknowledged: acknowledged,
		}
		if acknowledged {
			receipt.Acknowledged++
			continue
		}
		return want, receipt, last, ftlcheckpointbankpublish.ErrProgramUnacknowledged
	}
	return want, receipt, last, nil
}

// referenceProgramPage is an independent Boolean byte model for the fixture's
// erased slot. Programmed tracks a command even when a prefix changes no bits.
func referenceProgramPage(page *nandblockerasecuts.Page, payload []byte, cut ftlnandrelocation.Cut) (bool, bool, error) {
	if len(page.Bytes) != len(payload) || page.Programmed {
		return false, false, errors.New("reference page is not erased")
	}
	for _, value := range page.Bytes {
		if value != 0xff {
			return false, false, errors.New("reference page has non-erased bits")
		}
	}
	programmed, acknowledged := false, false
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
		if cut.PrefixBytes != 0 {
			return false, false, nandpageprogramcuts.ErrInvalidCut
		}
	case nandpageprogramcuts.AfterPrefix:
		if cut.PrefixBytes < 0 || cut.PrefixBytes >= len(payload) {
			return false, false, nandpageprogramcuts.ErrInvalidCut
		}
		copy(page.Bytes[:cut.PrefixBytes], payload[:cut.PrefixBytes])
		programmed = true
	case nandpageprogramcuts.AfterMedia:
		if cut.PrefixBytes != 0 {
			return false, false, nandpageprogramcuts.ErrInvalidCut
		}
		copy(page.Bytes, payload)
		programmed = true
	case nandpageprogramcuts.Complete:
		if cut.PrefixBytes != 0 {
			return false, false, nandpageprogramcuts.ErrInvalidCut
		}
		copy(page.Bytes, payload)
		programmed, acknowledged = true, true
	default:
		return false, false, nandpageprogramcuts.ErrInvalidCut
	}
	page.Programmed = programmed
	return programmed, acknowledged, nil
}

func cloneMedia(media ftlnandrelocation.MediaObservation) ftlnandrelocation.MediaObservation {
	copy := media
	copy.Blocks = make([]nandblockerasecuts.Block, len(media.Blocks))
	for blockIndex, block := range media.Blocks {
		copy.Blocks[blockIndex] = block
		copy.Blocks[blockIndex].Pages = make([]nandblockerasecuts.Page, len(block.Pages))
		for pageIndex, page := range block.Pages {
			copy.Blocks[blockIndex].Pages[pageIndex] = nandblockerasecuts.Page{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
		}
	}
	return copy
}

func mountVersioned(f fixture, device ftlnandrelocation.Device) (ftlcheckpointbankmount.VersionedState, error) {
	media, err := device.ObserveMedia()
	if err != nil {
		return ftlcheckpointbankmount.VersionedState{}, err
	}
	area, err := ftlcheckpointlayout.New(f.metadata, f.bankA, f.bankB)
	if err != nil {
		return ftlcheckpointbankmount.VersionedState{}, err
	}
	read := readCaptured(media, f.profile)
	observeLead := func(slot ftlcheckpointlayout.Slot) (ftlcheckpointbankselection.LeadEraseObservation, error) {
		if slot.Block < 0 || slot.Block >= int64(len(media.Blocks)) {
			return ftlcheckpointbankselection.LeadEraseObservation{}, nandinservicereadfaults.ErrBlock
		}
		if slot.Page < 0 || slot.Page >= media.PagesPerBlock {
			return ftlcheckpointbankselection.LeadEraseObservation{}, nandinservicereadfaults.ErrPage
		}
		block := media.Blocks[int(slot.Block)]
		return ftlcheckpointbankselection.LeadEraseObservation{CompletedErases: block.CompletedErases, IncompleteErase: block.IncompleteErase}, nil
	}
	return ftlcheckpointbankmount.MountVersioned(area, read, observeLead)
}

func selectBankMedia(media ftlnandrelocation.MediaObservation, bank ftlcheckpointlayout.Bank, bankA, bankB []int64) []nandblockerasecuts.Block {
	blocks := bankA
	if bank == ftlcheckpointlayout.BankB {
		blocks = bankB
	}
	result := make([]nandblockerasecuts.Block, len(blocks))
	for index, block := range blocks {
		result[index] = media.Blocks[int(block)]
	}
	return result
}

func changedBlocks(before, after ftlnandrelocation.MediaObservation) []int64 {
	var changed []int64
	for block := range before.Blocks {
		if !reflect.DeepEqual(before.Blocks[block], after.Blocks[block]) {
			changed = append(changed, int64(block))
		}
	}
	return changed
}

func newMultiBlockFrameFixture(t testing.TB, oldBank ftlcheckpointlayout.Bank) fixture {
	t.Helper()
	const blocks, pagesPerBlock, logicalPages = int64(12), int64(2), int64(4)
	const physicalPages = blocks * pagesPerBlock
	device, err := ftlnandrelocation.NewWithEraseBlocks(logicalPages, physicalPages, 53, pagesPerBlock, 8)
	if err != nil {
		t.Fatal(err)
	}
	metadata, err := ftlmetadatalayout.New(blocks, pagesPerBlock, []int64{0, 1, 2, 3, 4, 5, 6, 7})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(physicalPages, pagesPerBlock, nil)
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(int(blocks), int(pagesPerBlock))
	if err != nil {
		t.Fatal(err)
	}
	bankA, bankB := []int64{0, 2, 4, 6}, []int64{1, 3, 5, 7}
	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	owners := make([]ftlmappingreplayowners.Owner, logicalPages)
	for logical := int64(0); logical < logicalPages; logical++ {
		payload := make([]byte, 53)
		for index := range payload {
			payload[index] = byte(0x31 + logical + int64(index)%7)
		}
		next, receipt, writeErr := ftlmetadatadevice.WriteData(device, metadata, ledger, logical, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if writeErr != nil || !receipt.Acknowledged {
			t.Fatalf("seed live owner %d receipt=%#v err=%v", logical, receipt, writeErr)
		}
		device = next
		physical := receipt.Physical
		owners[logical] = ftlmappingreplayowners.Owner{Logical: logical, Physical: physical, PublicationSequence: uint64(logical + 1), CompletedErases: 0}
	}
	last := ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: uint64(logicalPages), Logical: logicalPages - 1, Physical: owners[logicalPages-1].Physical, CompletedErases: 0},
	}
	snapshot := ftlcheckpointrecord.Record{LogicalPages: logicalPages, PhysicalPages: physicalPages, HasLast: true, Last: last, Owners: owners}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	_, err = ftlcheckpointbankpublish.Publish(area, oldBank, 1, snapshot, 0, readCaptured(media, profile),
		func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
			next, receipt, programErr := ftlmetadatadevice.ProgramCheckpointSlot(device, metadata, ledger, profile, slot.Block, slot.Page, payload, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
			device = next
			return receipt.Acknowledged, programErr
		})
	if err != nil {
		t.Fatalf("seed multi-block checkpoint: %v", err)
	}
	media, err = device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return fixture{device: device, media: media, metadata: metadata, ledger: ledger, profile: profile, area: area, bankA: bankA, bankB: bankB, pagesPerBlock: pagesPerBlock, physicalPages: physicalPages}
}

func TestPublishRetainsSuccessiveDeviceAcrossTwoTargetBlocks(t *testing.T) {
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(fmt.Sprintf("old-bank-%d", oldBank), func(t *testing.T) {
			f := newMultiBlockFrameFixture(t, oldBank)
			prepared, err := ftlcheckpointbankreplacement.PrepareCapturedSuccessor(f.media, f.metadata, f.profile, f.bankA, f.bankB)
			if err != nil {
				t.Fatal(err)
			}
			plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(prepared.Area, prepared.Target, prepared.Generation, prepared.Snapshot, 0,
				ftlcheckpointbankpublicationplan.Predecessor{Generation: prepared.PredecessorGeneration, LeadErases: prepared.PredecessorLeadErases})
			if err != nil {
				t.Fatal(err)
			}
			oldState, oldErr := mountVersioned(f, f.device)
			if oldErr != nil || !reflect.DeepEqual(oldState.Owners, prepared.Snapshot.Owners) || !oldState.HasLast || oldState.Last.Mapping != prepared.Snapshot.Last.Mapping {
				t.Fatalf("seeded live-owner checkpoint mismatch: state=%#v err=%v", oldState, oldErr)
			}
			if len(plan.Writes) != 4 || plan.Writes[0].Slot.Block == plan.Writes[len(plan.Writes)-1].Slot.Block {
				t.Fatalf("fixture does not span two target blocks: write-count=%d first=%#v last=%#v", len(plan.Writes), plan.Writes[0].Slot, plan.Writes[len(plan.Writes)-1].Slot)
			}
			authority := plan.Writes[len(plan.Writes)-1].Slot
			latest, result, publishErr := Publish(f.device, f.metadata, f.ledger, f.profile, f.bankA, f.bankB,
				func(slot ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
					if slot == authority {
						return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
					}
					return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
				})
			want, wantPublication, wantLast, modelErr := referencePublish(f.media, plan.Writes, len(plan.Writes)-1, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
			if modelErr != ftlcheckpointbankpublish.ErrProgramUnacknowledged || publishErr != modelErr || !reflect.DeepEqual(observed(t, latest), want) {
				t.Fatalf("cross-block authority cut image/error mismatch: model=%v publish=%v", modelErr, publishErr)
			}
			if result.Publication != wantPublication || result.LastProgram != wantLast || result.LastProgram.Acknowledged {
				t.Fatalf("cross-block receipts=%#v/%#v want=%#v/%#v", result.Publication, result.LastProgram, wantPublication, wantLast)
			}
			changed := changedBlocks(f.media, want)
			wantChanged := []int64{plan.Writes[0].Slot.Block}
			for _, write := range plan.Writes[1:] {
				if wantChanged[len(wantChanged)-1] != write.Slot.Block {
					wantChanged = append(wantChanged, write.Slot.Block)
				}
			}
			if !reflect.DeepEqual(changed, wantChanged) {
				t.Fatalf("cross-block changed blocks=%v want=%v", changed, wantChanged)
			}
			state, mountErr := mountVersioned(f, latest)
			if mountErr != nil || state.Authority.Generation != 2 || state.PredecessorGeneration != 1 {
				t.Fatalf("lost-ack cold mount state=%#v err=%v", state, mountErr)
			}
			if !reflect.DeepEqual(observed(t, f.device), f.media) {
				t.Fatal("cross-block publication mutated input device")
			}
		})
	}
}

func TestPublishPreflightAndLowerRefusalsHaveNoPhysicalEffect(t *testing.T) {
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(fmt.Sprintf("protected-read-old-%d", oldBank), func(t *testing.T) {
			f := newFixture(t, oldBank)
			targetBank := f.bankB
			if oldBank == ftlcheckpointlayout.BankB {
				targetBank = f.bankA
			}
			target := targetBank[len(targetBank)-1]
			profile, err := f.profile.MarkUnavailable(int(target))
			if err != nil {
				t.Fatal(err)
			}
			calls := 0
			latest, result, publishErr := Publish(f.device, f.metadata, f.ledger, profile, f.bankA, f.bankB,
				func(ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
					calls++
					return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
				})
			if !errors.Is(publishErr, nandinservicereadfaults.ErrBlockUnavailable) || result != (Result{}) || calls != 0 {
				t.Fatalf("protected read refusal latest/result/err/calls=%#v/%#v/%v/%d", latest, result, publishErr, calls)
			}
			if !reflect.DeepEqual(observed(t, latest), f.media) || !reflect.DeepEqual(observed(t, f.device), f.media) {
				t.Fatal("protected read refusal changed media")
			}
		})
	}

	t.Run("retired-target-lower-guard", func(t *testing.T) {
		f := newFixture(t, ftlcheckpointlayout.BankA)
		target := f.bankB[0]
		ledger, err := ftlallocationretirement.New(testPhysicalPages, testPagesPerBlock, []int64{target})
		if err != nil {
			t.Fatal(err)
		}
		calls := 0
		latest, result, publishErr := Publish(f.device, f.metadata, ledger, f.profile, f.bankA, f.bankB,
			func(ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
				calls++
				return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
			})
		wantErr := ftlmetadatafences.MetadataBlockExcluded{Block: target}
		if publishErr != wantErr || calls != 1 || result.Publication != (ftlcheckpointbankpublish.Receipt{Attempted: 1}) || result.LastProgram != (ftlnandrelocation.UnownedProgramReceipt{}) {
			t.Fatalf("lower refusal result=%#v err=%v calls=%d want=%#v", result, publishErr, calls, wantErr)
		}
		if !reflect.DeepEqual(observed(t, latest), f.media) || !reflect.DeepEqual(observed(t, f.device), f.media) {
			t.Fatal("lower preflight refusal changed media")
		}
	})

	t.Run("already-used-target", func(t *testing.T) {
		f := newFixture(t, ftlcheckpointlayout.BankA)
		target := f.bankB[len(f.bankB)-1]
		dirtyPayload := erasedPayload()
		dirtyPayload[0] = 0x41
		dirtyPayload[52] = 0
		dirty, _, err := f.device.ProgramUnownedPage(target, f.pagesPerBlock-1, dirtyPayload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		before := observed(t, dirty)
		calls := 0
		latest, result, publishErr := Publish(dirty, f.metadata, f.ledger, f.profile, f.bankA, f.bankB,
			func(ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
				calls++
				return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
			})
		if publishErr != ftlcheckpointbankpublish.ErrBankNotErased || result != (Result{}) || calls != 0 {
			t.Fatalf("used target result=%#v err=%v calls=%d", result, publishErr, calls)
		}
		if !reflect.DeepEqual(observed(t, latest), before) || !reflect.DeepEqual(observed(t, dirty), before) {
			t.Fatal("used target refusal changed media")
		}
	})
}

func TestPublishReturnsPhysicalStateAfterLostAckControl(t *testing.T) {
	f := newFixture(t, ftlcheckpointlayout.BankA)
	before := observed(t, f.device)
	prepared, err := ftlcheckpointbankreplacement.PrepareCapturedSuccessor(f.media, f.metadata, f.profile, f.bankA, f.bankB)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(prepared.Area, prepared.Target, prepared.Generation, prepared.Snapshot, 0,
		ftlcheckpointbankpublicationplan.Predecessor{Generation: prepared.PredecessorGeneration, LeadErases: prepared.PredecessorLeadErases})
	if err != nil {
		t.Fatal(err)
	}
	latest, result, publishErr := Publish(f.device, f.metadata, f.ledger, f.profile, f.bankA, f.bankB,
		func(slot ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
			if slot == plan.Writes[0].Slot {
				return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
			}
			return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
		})
	if publishErr != ftlcheckpointbankpublish.ErrProgramUnacknowledged || result.Publication != (ftlcheckpointbankpublish.Receipt{Attempted: 1}) || !result.LastProgram.Programmed || result.LastProgram.Acknowledged {
		t.Fatalf("lost fragment acknowledgement result=%#v err=%v", result, publishErr)
	}
	got := observed(t, latest)
	want, _, _, modelErr := referencePublish(before, plan.Writes, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if modelErr != ftlcheckpointbankpublish.ErrProgramUnacknowledged || !reflect.DeepEqual(got, want) {
		t.Fatal("returned device omitted lower media effect")
	}
	if !reflect.DeepEqual(observed(t, f.device), before) {
		t.Fatal("input device changed")
	}
}

func TestPublishPreservesLostAuthorityAcknowledgementControl(t *testing.T) {
	f := newFixture(t, ftlcheckpointlayout.BankA)
	prepared, err := ftlcheckpointbankreplacement.PrepareCapturedSuccessor(f.media, f.metadata, f.profile, f.bankA, f.bankB)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(prepared.Area, prepared.Target, prepared.Generation, prepared.Snapshot, 0,
		ftlcheckpointbankpublicationplan.Predecessor{Generation: prepared.PredecessorGeneration, LeadErases: prepared.PredecessorLeadErases})
	if err != nil {
		t.Fatal(err)
	}
	latest, result, publishErr := Publish(f.device, f.metadata, f.ledger, f.profile, f.bankA, f.bankB,
		func(slot ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
			if slot == plan.Writes[len(plan.Writes)-1].Slot {
				return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
			}
			return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
		})
	if publishErr != ftlcheckpointbankpublish.ErrProgramUnacknowledged || result.Publication != (ftlcheckpointbankpublish.Receipt{Attempted: 2, Acknowledged: 1}) || !result.LastProgram.Programmed || result.LastProgram.Acknowledged {
		t.Fatalf("authority lost acknowledgement was invented: result=%#v err=%v", result, publishErr)
	}
	state, mountErr := mountVersioned(f, latest)
	if mountErr != nil || state.Authority.Generation != 2 {
		t.Fatalf("durable lost-ack authority was not cold-selected: state=%#v err=%v", state, mountErr)
	}
}

func TestPublishMalformedPartitionReturnsFirstLayoutRefusal(t *testing.T) {
	f := newFixture(t, ftlcheckpointlayout.BankA)
	badBankA := []int64{0, 0}
	calls := 0
	latest, result, err := Publish(f.device, f.metadata, f.ledger, f.profile, badBankA, f.bankB,
		func(ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
			calls++
			return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
		})
	if err != ftlcheckpointlayout.ErrBlockOrder || result != (Result{}) || calls != 0 {
		t.Fatalf("malformed partition latest/result/err/calls=%#v/%#v/%v/%d", latest, result, err, calls)
	}
	if !reflect.DeepEqual(observed(t, latest), f.media) || !reflect.DeepEqual(observed(t, f.device), f.media) {
		t.Fatal("malformed partition refusal changed media")
	}
}

func TestPublishRefusesLiveOwnerInPredecessorMetadataBlock(t *testing.T) {
	device, err := ftlnandrelocation.NewWithEraseBlocks(testLogicalPages, testPhysicalPages, 53, testPagesPerBlock, 8)
	if err != nil {
		t.Fatal(err)
	}
	metadata, err := ftlmetadatalayout.New(testBlocks, testPagesPerBlock, []int64{0, 1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(testPhysicalPages, testPagesPerBlock, nil)
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(int(testBlocks), int(testPagesPerBlock))
	if err != nil {
		t.Fatal(err)
	}
	bankA, bankB := []int64{0, 2}, []int64{1, 3}
	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ftlcheckpointbankpublicationplan.Compose(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Writes) < 2 {
		t.Fatalf("v1 checkpoint plan has too few writes: %d", len(plan.Writes))
	}
	// Give the predecessor's first encoded fragment a live logical owner at
	// that exact physical coordinate. The raw checkpoint bytes still mount as
	// an empty-owner checkpoint; the owner lives only in the physical device map.
	fragment := plan.Writes[0]
	physical := fragment.Slot.Block*testPagesPerBlock + fragment.Slot.Page
	excluded := make([]bool, int(testPhysicalPages))
	for page := range excluded {
		excluded[page] = true
	}
	excluded[int(physical)] = false
	owned, ownerReceipt, err := device.WriteExcluding(0, fragment.Payload[:], ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, excluded)
	if err != nil || !ownerReceipt.Acknowledged || ownerReceipt.Physical != physical {
		t.Fatalf("seed predecessor fragment owner receipt=%#v err=%v", ownerReceipt, err)
	}
	device = owned
	for _, write := range plan.Writes[1:] {
		device, _, err = device.ProgramUnownedPage(write.Slot.Block, write.Slot.Page, write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatalf("seed predecessor checkpoint slot=%#v: %v", write.Slot, err)
		}
	}
	before := observed(t, device)
	f := fixture{device: device, media: before, metadata: metadata, ledger: ledger, profile: profile, bankA: bankA, bankB: bankB, pagesPerBlock: testPagesPerBlock, physicalPages: testPhysicalPages}
	state, mountErr := mountVersioned(f, device)
	if mountErr != nil || state.Authority.Generation != 1 || len(state.Owners) != 0 {
		t.Fatalf("raw predecessor did not mount independently of device owner: state=%#v err=%v", state, mountErr)
	}
	calls := 0
	latest, result, publishErr := Publish(device, metadata, ledger, profile, bankA, bankB,
		func(ftlcheckpointlayout.Slot) ftlnandrelocation.Cut {
			calls++
			return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
		})
	wantErr := ftlmetadatadevice.MetadataBlockHasOwners{Block: fragment.Slot.Block}
	if publishErr != wantErr || calls != 1 || result.Publication != (ftlcheckpointbankpublish.Receipt{Attempted: 1}) || result.LastProgram != (ftlnandrelocation.UnownedProgramReceipt{}) {
		t.Fatalf("reserved predecessor owner latest/result/err/calls=%#v/%#v/%v/%d want=%#v", latest, result, publishErr, calls, wantErr)
	}
	if !reflect.DeepEqual(observed(t, latest), before) || !reflect.DeepEqual(observed(t, device), before) {
		t.Fatal("reserved predecessor owner refusal changed raw media")
	}
	latestOwners, ownerErr := latest.ObserveReclamation()
	inputOwners, inputErr := device.ObserveReclamation()
	if ownerErr != nil || inputErr != nil || !reflect.DeepEqual(latestOwners.PhysicalStatus, inputOwners.PhysicalStatus) || latestOwners.PhysicalStatus[int(physical)] != ftlpagemap.Live {
		t.Fatalf("reserved predecessor owner refusal changed live map: latest=%#v input=%#v errors=%v/%v", latestOwners.PhysicalStatus, inputOwners.PhysicalStatus, ownerErr, inputErr)
	}
	afterState, afterErr := mountVersioned(f, latest)
	if afterErr != nil || !reflect.DeepEqual(afterState, state) {
		t.Fatalf("reserved predecessor owner refusal changed cold mount: after=%#v err=%v before=%#v", afterState, afterErr, state)
	}
}

func FuzzPublishSuccessorCuts(f *testing.F) {
	for _, seed := range [][5]byte{
		{0, 0, 3, 0, 0}, {1, 1, 3, 0, 1}, {0, 0, 1, 52, 0},
		{1, 3, 1, 1, 1}, {0, 2, 2, 0, 0}, {1, 0, 255, 255, 3},
		{0, 1, 2, 1, 2},
	} {
		f.Add(seed[0], seed[1], seed[2], seed[3], seed[4])
	}
	f.Fuzz(func(t *testing.T, oldBankByte, writeByte, kindByte, prefixByte, shapeByte byte) {
		oldBank := ftlcheckpointlayout.Bank(oldBankByte & 1)
		fixture := newFixture(t, oldBank)
		if shapeByte&1 != 0 {
			fixture = newMultiBlockFrameFixture(t, oldBank)
		}
		prepared, err := ftlcheckpointbankreplacement.PrepareCapturedSuccessor(fixture.media, fixture.metadata, fixture.profile, fixture.bankA, fixture.bankB)
		if err != nil {
			t.Fatal(err)
		}
		plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(prepared.Area, prepared.Target, prepared.Generation, prepared.Snapshot, 0,
			ftlcheckpointbankpublicationplan.Predecessor{Generation: prepared.PredecessorGeneration, LeadErases: prepared.PredecessorLeadErases})
		if err != nil {
			t.Fatal(err)
		}
		writeIndex := int(writeByte) % len(plan.Writes)
		cut := ftlnandrelocation.Cut{}
		if shapeByte&2 != 0 {
			cut.Kind = nandpageprogramcuts.CutKind(kindByte)
			cut.PrefixBytes = int(int8(prefixByte))
		} else {
			cut.Kind = nandpageprogramcuts.CutKind(kindByte % 4)
			if cut.Kind == nandpageprogramcuts.AfterPrefix {
				cut.PrefixBytes = int(prefixByte % 53)
			}
		}
		selected := make(map[ftlcheckpointlayout.Slot]ftlnandrelocation.Cut, len(plan.Writes))
		for index, write := range plan.Writes {
			if index == writeIndex {
				selected[write.Slot] = cut
			} else {
				selected[write.Slot] = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
			}
		}
		latest, result, publishErr := Publish(fixture.device, fixture.metadata, fixture.ledger, fixture.profile, fixture.bankA, fixture.bankB,
			func(slot ftlcheckpointlayout.Slot) ftlnandrelocation.Cut { return selected[slot] })
		wantMedia, wantReceipt, wantLast, wantErr := referencePublish(fixture.media, plan.Writes, writeIndex, cut)
		if !reflect.DeepEqual(observed(t, latest), wantMedia) {
			t.Fatalf("cut=%+v write=%d returned raw image differs from independent model", cut, writeIndex)
		}
		if result.Publication != wantReceipt || publishErr != wantErr {
			t.Fatalf("cut=%+v write=%d result/error=%#v/%v want=%#v/%v", cut, writeIndex, result.Publication, publishErr, wantReceipt, wantErr)
		}
		if result.LastProgram != wantLast {
			t.Fatalf("cut=%+v write=%d last receipt=%#v want=%#v", cut, writeIndex, result.LastProgram, wantLast)
		}
		state, mountErr := mountVersioned(fixture, latest)
		wantGeneration := uint64(1)
		if wantReceipt.Acknowledged == len(plan.Writes) || (wantLast.Programmed && wantReceipt.Attempted == len(plan.Writes) && cut.Kind == nandpageprogramcuts.AfterMedia) {
			wantGeneration = 2
		}
		if mountErr != nil || state.Authority.Generation != wantGeneration {
			t.Fatalf("cut=%+v write=%d cold generation=%d err=%v want=%d", cut, writeIndex, state.Authority.Generation, mountErr, wantGeneration)
		}
		if !reflect.DeepEqual(observed(t, fixture.device), fixture.media) {
			t.Fatal("fuzz publication changed input image")
		}
	})
}
