package ftlcheckpointdisplacedleadresume

import (
	"bytes"
	"fmt"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointcapturedmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-captured-mount"
	ftlcheckpointdisplacedleaderase "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-erase"
	ftlcheckpointdisplacedleadqualification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-qualification"
	ftlcheckpointdisplacedleadresumequalification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-resume-qualification"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	blocks = int64(8)
	ppb    = int64(8)
	phys   = blocks * ppb
)

type fixture struct {
	device   ftlnandrelocation.Device
	metadata ftlmetadatalayout.Layout
	ledger   ftlallocationretirement.Ledger
	profile  nandinservicereadfaults.Profile
	a, b     []int64
	selected ftlcheckpointlayout.Bank
}

func makeFixture(t testing.TB, selected ftlcheckpointlayout.Bank) fixture {
	return makeFixtureWithRecord(t, selected, testRecord())
}

func makeFixtureWithRecord(t testing.TB, selected ftlcheckpointlayout.Bank, record ftlcheckpointrecord.Record) fixture {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(8, phys, 53, ppb, 10)
	if err != nil {
		t.Fatal(err)
	}
	metadata, err := ftlmetadatalayout.New(blocks, ppb, []int64{0, 1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(phys, ppb, nil)
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(int(blocks), int(ppb))
	if err != nil {
		t.Fatal(err)
	}
	a, b := []int64{0, 2}, []int64{1, 3}
	counts := []int{2, 1, 4, 3, 4, 0, 0, 0}
	for block, count := range counts {
		for iteration := 0; iteration < count; iteration++ {
			device, _, err = device.ProgramUnownedPage(int64(block), 0, bytes.Repeat([]byte{0x11}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if err != nil {
				t.Fatalf("seed block %d wear program: %v", block, err)
			}
			next, receipt, eraseErr := device.EraseBlock(int64(block), nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
			if eraseErr != nil || !receipt.Acknowledged {
				t.Fatalf("seed block %d wear erase: receipt=%#v err=%v", block, receipt, eraseErr)
			}
			device = next
		}
	}
	// The checkpoint record names one durable data owner. Program its actual
	// page after seeding wear so terminal-owner qualification checks real bytes.
	device, _, err = device.ProgramUnownedPage(4, 0, bytes.Repeat([]byte{0x37}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatalf("seed durable owner data: %v", err)
	}
	area, err := ftlcheckpointlayout.New(metadata, a, b)
	if err != nil {
		t.Fatal(err)
	}
	old := ftlcheckpointlayout.BankA
	if selected == ftlcheckpointlayout.BankA {
		old = ftlcheckpointlayout.BankB
	}
	device = publish(t, device, area, old, 1, record, nil)
	lead := a[0]
	if old == ftlcheckpointlayout.BankB {
		lead = b[0]
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	predecessor := ftlcheckpointbankpublicationplan.Predecessor{
		Generation: 1, LeadErases: media.Blocks[int(lead)].CompletedErases,
	}
	device = publish(t, device, area, selected, 2, record, &predecessor)
	return fixture{device: device, metadata: metadata, ledger: ledger, profile: profile, a: a, b: b, selected: selected}
}

func testRecord() ftlcheckpointrecord.Record {
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 32, CompletedErases: 4}
	last := ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: mapping,
	}
	return ftlcheckpointrecord.Record{
		LogicalPages: 8, PhysicalPages: 64, HasLast: true, Last: last,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 32, PublicationSequence: 1, CompletedErases: 4}},
	}
}

func publish(t testing.TB, device ftlnandrelocation.Device, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, record ftlcheckpointrecord.Record, predecessor *ftlcheckpointbankpublicationplan.Predecessor) ftlnandrelocation.Device {
	t.Helper()
	var plan ftlcheckpointbankpublicationplan.Plan
	var err error
	if predecessor == nil {
		plan, err = ftlcheckpointbankpublicationplan.Compose(area, bank, generation, record, 0)
	} else {
		plan, err = ftlcheckpointbankpublicationplan.ComposeSuccessor(area, bank, generation, record, 0, *predecessor)
	}
	if err != nil {
		t.Fatal(err)
	}
	for _, write := range plan.Writes {
		next, receipt, programErr := device.ProgramUnownedPage(write.Slot.Block, write.Slot.Page, write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if programErr != nil || !receipt.Programmed || !receipt.Acknowledged {
			t.Fatalf("seed checkpoint slot=%#v receipt=%#v err=%v", write.Slot, receipt, programErr)
		}
		device = next
	}
	return device
}

func interruptedFixture(t testing.TB, selected ftlcheckpointlayout.Bank, firstPrefix int) (fixture, ftlnandrelocation.Device, ftlcheckpointdisplacedleaderase.Result, ftlnandrelocation.MediaObservation) {
	t.Helper()
	f := makeFixture(t, selected)
	before := f.device
	latest, result, err := ftlcheckpointdisplacedleaderase.Erase(
		before, f.metadata, f.ledger, f.profile, f.a, f.b,
		ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: firstPrefix},
	)
	if err != nil || !result.Attempted {
		t.Fatalf("initial E235 interruption prefix=%d: result=%#v err=%v", firstPrefix, result, err)
	}
	f.device = latest
	media, err := latest.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return f, before, result, media
}

func TestResumeBothOrientationsNestedCuts(t *testing.T) {
	secondCuts := []ftlnandrelocation.EraseCut{{Kind: nandblockerasecuts.BeforeAccept}}
	for prefix := 0; prefix < int(ppb); prefix++ {
		secondCuts = append(secondCuts, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
	}
	secondCuts = append(secondCuts, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia}, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		for firstPrefix := 0; firstPrefix < int(ppb); firstPrefix++ {
			for _, secondCut := range secondCuts {
				name := fmt.Sprintf("selected-%d-first-%d-second-kind-%d-prefix-%d", selected, firstPrefix, secondCut.Kind, secondCut.PrefixPages)
				t.Run(name, func(t *testing.T) {
					f, original, first, beforeMedia := interruptedFixture(t, selected, firstPrefix)
					originalSnapshot := original.Snapshot()
					beforeResume := f.device.Snapshot()
					beforeMount, err := ftlcheckpointcapturedmount.Mount(beforeMedia, f.metadata, f.profile, f.a, f.b)
					if err != nil {
						t.Fatalf("cold mount before warm resume: %v", err)
					}
					if beforeMount.Mounted.Authority.Generation != 2 || beforeMount.Mounted.Authority.Bank != uint8(selected) {
						t.Fatalf("pre-resume mount selected=%+v", beforeMount.Mounted.Authority)
					}
					if firstPrefix == int(ppb)-1 {
						for page, raw := range beforeMedia.Blocks[int(first.Qualification.LeadBlock)].Pages {
							if raw.Programmed {
								t.Fatalf("all-marker-cleared input still has programmed lead page %d", page)
							}
						}
					}
					qualification, qualifyErr := ftlcheckpointdisplacedleadresumequalification.QualifyWarm(f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
					if qualifyErr != nil {
						t.Fatalf("warm qualification after first prefix=%d: %v", firstPrefix, qualifyErr)
					}
					if qualification.LeadBlock != first.Qualification.LeadBlock || qualification.PriorCompletedErases != first.Qualification.PriorCompletedErases || qualification.SuccessorBank != selected {
						t.Fatalf("warm qualification=%+v initial=%+v", qualification, first.Qualification)
					}
					latest, result, resumeErr := Resume(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, secondCut)
					wantSnapshot, wantMedia, wantReceipt, wantErr := referenceResume(beforeResume, beforeMedia, qualification.LeadBlock, secondCut)
					if resumeErr != wantErr {
						t.Fatalf("Resume error=%v want=%v", resumeErr, wantErr)
					}
					if result.Erase.Acknowledged && !wantReceipt.Acknowledged {
						t.Fatal("erase acknowledgement was invented")
					}
					if result.Qualification != qualification || !result.Attempted || result.Erase != wantReceipt {
						if result.Attempted && result.Erase.Block != qualification.LeadBlock {
							t.Fatalf("resume returned a receipt for the wrong block: got=%d want=%d", result.Erase.Block, qualification.LeadBlock)
						}
						t.Fatalf("result=%#v want qualification=%#v attempt=true receipt=%#v", result, qualification, wantReceipt)
					}
					gotSnapshot := latest.Snapshot()
					gotMedia, captureErr := latest.ObserveMedia()
					if captureErr != nil || !reflect.DeepEqual(gotSnapshot, wantSnapshot) || !reflect.DeepEqual(gotMedia, wantMedia) {
						t.Fatalf("resume changed wrong state: capture=%v snapshot=%t map=%t pages=%t media=%t", captureErr, reflect.DeepEqual(gotSnapshot, wantSnapshot), reflect.DeepEqual(gotSnapshot.Map, wantSnapshot.Map), reflect.DeepEqual(gotSnapshot.Pages, wantSnapshot.Pages), reflect.DeepEqual(gotMedia, wantMedia))
					}
					if !reflect.DeepEqual(f.device.Snapshot(), beforeResume) || !reflect.DeepEqual(original.Snapshot(), originalSnapshot) {
						t.Fatal("Resume changed an immutable caller input")
					}
					changed := changedMediaBlocks(beforeMedia, gotMedia)
					if len(changed) != 0 && !reflect.DeepEqual(changed, []int{int(qualification.LeadBlock)}) {
						t.Fatalf("resume changed unrelated blocks: got=%v lead=%d", changed, qualification.LeadBlock)
					}
					afterMount, mountErr := ftlcheckpointcapturedmount.Mount(gotMedia, f.metadata, f.profile, f.a, f.b)
					if mountErr != nil || afterMount.Mounted.Authority.Generation != beforeMount.Mounted.Authority.Generation || afterMount.Mounted.Authority.Bank != beforeMount.Mounted.Authority.Bank || afterMount.Mounted.HasLast != beforeMount.Mounted.HasLast || !reflect.DeepEqual(afterMount.Mounted.Last, beforeMount.Mounted.Last) || !reflect.DeepEqual(afterMount.Mounted.Owners, beforeMount.Mounted.Owners) {
						t.Fatalf("cold mount after second cut=%+v selected=%+v err=%v", secondCut, afterMount.Mounted.Authority, mountErr)
					}
				})
			}
		}
	}
}

func referenceResume(before ftlnandrelocation.Snapshot, beforeMedia ftlnandrelocation.MediaObservation, block int64, cut ftlnandrelocation.EraseCut) (ftlnandrelocation.Snapshot, ftlnandrelocation.MediaObservation, ftlnandrelocation.EraseReceipt, error) {
	wantSnapshot := cloneSnapshot(before)
	wantMedia := cloneMedia(beforeMedia)
	if err := validReferenceCut(cut); err != nil {
		return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{}, err
	}
	if cut.Kind == nandblockerasecuts.BeforeAccept {
		return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{Block: block}, nil
	}
	prefix := int(ppb)
	if cut.Kind == nandblockerasecuts.AfterPrefix {
		prefix = cut.PrefixPages
	}
	first := block * ppb
	if cut.Kind == nandblockerasecuts.AfterPrefix {
		for page := 0; page < prefix; page++ {
			physical := int(first) + page
			setErased(wantSnapshot.Pages[physical].Bytes)
			wantSnapshot.Pages[physical].Programmed = false
			setErased(wantMedia.Blocks[int(block)].Pages[page].Bytes)
			wantMedia.Blocks[int(block)].Pages[page].Programmed = false
		}
		wantMedia.Blocks[int(block)].IncompleteErase = true
		return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{Block: block}, nil
	}
	for page := 0; page < int(ppb); page++ {
		physical := int(first) + page
		setErased(wantSnapshot.Pages[physical].Bytes)
		wantSnapshot.Pages[physical].Programmed = false
		setErased(wantMedia.Blocks[int(block)].Pages[page].Bytes)
		wantMedia.Blocks[int(block)].Pages[page].Programmed = false
		wantSnapshot.Map.PhysicalStatus[physical] = ftlpagemap.Free
	}
	wantMedia.Blocks[int(block)].IncompleteErase = false
	wantMedia.Blocks[int(block)].CompletedErases++
	return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{Block: block, Released: true, Acknowledged: cut.Kind == nandblockerasecuts.Complete}, nil
}

func cloneSnapshot(snapshot ftlnandrelocation.Snapshot) ftlnandrelocation.Snapshot {
	result := snapshot
	result.Map.LogicalToPhysical = append([]int64(nil), snapshot.Map.LogicalToPhysical...)
	result.Map.PhysicalStatus = append([]ftlpagemap.PhysicalStatus(nil), snapshot.Map.PhysicalStatus...)
	if snapshot.Map.Reservation != nil {
		reservation := *snapshot.Map.Reservation
		result.Map.Reservation = &reservation
	}
	result.Pages = make([]nandpageprogramcuts.PageState, len(snapshot.Pages))
	for index, page := range snapshot.Pages {
		result.Pages[index] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	}
	return result
}

func cloneMedia(media ftlnandrelocation.MediaObservation) ftlnandrelocation.MediaObservation {
	result := media
	result.Blocks = make([]nandblockerasecuts.Block, len(media.Blocks))
	for blockIndex, block := range media.Blocks {
		result.Blocks[blockIndex] = nandblockerasecuts.Block{CompletedErases: block.CompletedErases, IncompleteErase: block.IncompleteErase, Pages: make([]nandblockerasecuts.Page, len(block.Pages))}
		for pageIndex, page := range block.Pages {
			result.Blocks[blockIndex].Pages[pageIndex] = nandblockerasecuts.Page{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
		}
	}
	return result
}

func changedMediaBlocks(before, after ftlnandrelocation.MediaObservation) []int {
	var changed []int
	for block := range before.Blocks {
		if !reflect.DeepEqual(before.Blocks[block], after.Blocks[block]) {
			changed = append(changed, block)
		}
	}
	return changed
}

func setErased(page []byte) {
	for index := range page {
		page[index] = 0xff
	}
}

func validReferenceCut(cut ftlnandrelocation.EraseCut) error {
	switch cut.Kind {
	case nandblockerasecuts.BeforeAccept, nandblockerasecuts.AfterMedia, nandblockerasecuts.Complete:
		if cut.PrefixPages != 0 {
			return nandblockerasecuts.ErrInvalidCut
		}
	case nandblockerasecuts.AfterPrefix:
		if cut.PrefixPages < 0 || cut.PrefixPages >= int(ppb) {
			return nandblockerasecuts.ErrInvalidCut
		}
	default:
		return nandblockerasecuts.ErrInvalidCut
	}
	return nil
}

func TestResumeQualificationRefusalIsAtomic(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	before := f.device.Snapshot()
	media, err := f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	latest, result, resumeErr := Resume(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if resumeErr != ftlcheckpointdisplacedleadresumequalification.ErrLeadNotInterrupted || result != (Result{}) {
		t.Fatalf("warm qualification refusal was bypassed: result=%#v err=%v", result, resumeErr)
	}
	gotMedia, captureErr := latest.ObserveMedia()
	if captureErr != nil || !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(gotMedia, media) {
		t.Fatalf("qualification refusal changed device: capture=%v", captureErr)
	}
}

func TestResumeInvalidCutIsLowerRefusalAfterWarmQualification(t *testing.T) {
	f, _, _, _ := interruptedFixture(t, ftlcheckpointlayout.BankB, 3)
	before := f.device.Snapshot()
	media, err := f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	qualification, err := ftlcheckpointdisplacedleadresumequalification.QualifyWarm(f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
	if err != nil {
		t.Fatalf("warm qualification: %v", err)
	}
	latest, result, resumeErr := Resume(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int(ppb)})
	if resumeErr != nandblockerasecuts.ErrInvalidCut || result != (Result{Qualification: qualification, Attempted: true}) {
		t.Fatalf("invalid second cut result=%#v err=%v", result, resumeErr)
	}
	gotMedia, captureErr := latest.ObserveMedia()
	if captureErr != nil || !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(gotMedia, media) {
		t.Fatal("invalid second cut changed device")
	}
}

func TestResumeActiveIncompleteTargetPrecedesInvalidCut(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankB)
	active, err := f.device.BeginEvacuation(0)
	if err != nil {
		t.Fatalf("begin evacuation on intact stale predecessor: %v", err)
	}
	active, receipt, err := active.FinishEvacuation(ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 2})
	if err != nil || receipt.Block != 0 || receipt.Released || receipt.Acknowledged {
		t.Fatalf("interrupt active evacuation: receipt=%#v err=%v", receipt, err)
	}
	before := active.Snapshot()
	media, err := active.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	progress, activeFence := active.EvacuationProgress()
	if !activeFence || progress.Block != 0 || !progress.IncompleteErase {
		t.Fatalf("active incomplete fixture not retained: %+v active=%t", progress, activeFence)
	}
	qualification, err := ftlcheckpointdisplacedleadresumequalification.QualifyWarm(active, f.metadata, f.ledger, f.profile, f.a, f.b)
	if err != nil {
		t.Fatalf("warm qualification on active incomplete target: %v", err)
	}
	latest, result, resumeErr := Resume(active, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int(ppb)})
	if resumeErr != ftlnandrelocation.ErrEvacuationActive || result != (Result{Qualification: qualification, Attempted: true}) {
		t.Fatalf("active guard did not precede invalid cut: result=%#v err=%v", result, resumeErr)
	}
	gotMedia, captureErr := latest.ObserveMedia()
	gotProgress, stillActive := latest.EvacuationProgress()
	if captureErr != nil || !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(gotMedia, media) || !stillActive || gotProgress != progress {
		t.Fatalf("active refusal changed state: capture=%v progress=%+v active=%t", captureErr, gotProgress, stillActive)
	}
}

func TestResumeAfterLostAckIsIdempotentRefusal(t *testing.T) {
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(fmt.Sprintf("selected-%d", selected), func(t *testing.T) {
			f, _, _, _ := interruptedFixture(t, selected, 4)
			afterMedia, result, err := Resume(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
			if err != nil || !result.Attempted || result.Erase.Acknowledged || !result.Erase.Released {
				t.Fatalf("AfterMedia result=%#v err=%v", result, err)
			}
			beforeRetry := afterMedia.Snapshot()
			beforeRetryMedia, err := afterMedia.ObserveMedia()
			if err != nil {
				t.Fatal(err)
			}
			latest, retry, retryErr := Resume(afterMedia, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
			if retryErr != ftlcheckpointdisplacedleadqualification.ErrLeadAlreadyErased || retry != (Result{}) {
				t.Fatalf("retry after lost acknowledgement was not a qualification refusal: result=%#v err=%v", retry, retryErr)
			}
			afterRetryMedia, captureErr := latest.ObserveMedia()
			if captureErr != nil || !reflect.DeepEqual(latest.Snapshot(), beforeRetry) || !reflect.DeepEqual(afterRetryMedia, beforeRetryMedia) || !reflect.DeepEqual(afterMedia.Snapshot(), beforeRetry) {
				t.Fatalf("lost-ack retry changed state: capture=%v", captureErr)
			}
		})
	}
}

func FuzzResumeWarmLeadCuts(f *testing.F) {
	for _, seed := range [][5]byte{
		{0, 0, 0, byte(nandblockerasecuts.BeforeAccept), 0},
		{1, byte(ppb - 1), 0, byte(nandblockerasecuts.AfterPrefix), byte(ppb - 2)},
		{0, 3, 0, byte(nandblockerasecuts.AfterPrefix), 3},
		{1, byte(ppb - 1), 0, byte(nandblockerasecuts.AfterMedia), 0},
		{0, byte(ppb - 1), 0, byte(nandblockerasecuts.Complete), 0},
		{1, 2, 1, 255, 255},
	} {
		f.Add(seed[0], seed[1], seed[2], seed[3], seed[4])
	}
	f.Fuzz(func(t *testing.T, selectedByte, firstPrefixByte, modeByte, kindByte, prefixByte byte) {
		selected := ftlcheckpointlayout.Bank(selectedByte & 1)
		firstPrefix := int(firstPrefixByte) % int(ppb)
		secondCut := ftlnandrelocation.EraseCut{}
		if modeByte&1 == 0 {
			secondCut.Kind = nandblockerasecuts.CutKind(kindByte % 4)
			if secondCut.Kind == nandblockerasecuts.AfterPrefix {
				secondCut.PrefixPages = int(prefixByte) % int(ppb)
			}
		} else {
			secondCut.Kind = nandblockerasecuts.CutKind(kindByte)
			secondCut.PrefixPages = int(int8(prefixByte))
		}
		f, _, first, beforeMedia := interruptedFixture(t, selected, firstPrefix)
		before := f.device.Snapshot()
		qualification, err := ftlcheckpointdisplacedleadresumequalification.QualifyWarm(f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
		if err != nil {
			t.Fatalf("fuzz warm qualification first-prefix=%d: %v", firstPrefix, err)
		}
		if first.Qualification.LeadBlock != qualification.LeadBlock {
			t.Fatalf("warm target changed across cuts: first=%+v warm=%+v", first.Qualification, qualification)
		}
		latest, result, resumeErr := Resume(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, secondCut)
		wantSnapshot, wantMedia, wantReceipt, wantErr := referenceResume(before, beforeMedia, qualification.LeadBlock, secondCut)
		if resumeErr != wantErr || result != (Result{Qualification: qualification, Attempted: true, Erase: wantReceipt}) {
			t.Fatalf("second cut=%+v result=%#v err=%v want receipt=%#v err=%v", secondCut, result, resumeErr, wantReceipt, wantErr)
		}
		if !reflect.DeepEqual(latest.Snapshot(), wantSnapshot) {
			t.Fatalf("second cut=%+v state differs from independent warm erase model", secondCut)
		}
		gotMedia, err := latest.ObserveMedia()
		if err != nil || !reflect.DeepEqual(gotMedia, wantMedia) {
			t.Fatalf("second cut=%+v physical image differs from independent model: %v", secondCut, err)
		}
	})
}
