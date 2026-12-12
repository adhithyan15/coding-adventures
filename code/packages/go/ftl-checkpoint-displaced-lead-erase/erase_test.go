package ftlcheckpointdisplacedleaderase

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointcapturedmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-captured-mount"
	ftlcheckpointdisplacedleadqualification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-qualification"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlterminalowner "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner"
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

func TestEraseBothOrientationsAllCuts(t *testing.T) {
	cuts := []ftlnandrelocation.EraseCut{{Kind: nandblockerasecuts.BeforeAccept}}
	for prefix := 0; prefix < int(ppb); prefix++ {
		cuts = append(cuts, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
	}
	cuts = append(cuts, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia}, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		for _, cut := range cuts {
			name := fmt.Sprintf("selected-%d-kind-%d-prefix-%d", selected, cut.Kind, cut.PrefixPages)
			t.Run(name, func(t *testing.T) {
				f := makeFixture(t, selected)
				beforeSnapshot := f.device.Snapshot()
				beforeMedia, err := f.device.ObserveMedia()
				if err != nil {
					t.Fatal(err)
				}
				beforeMount, err := ftlcheckpointcapturedmount.Mount(beforeMedia, f.metadata, f.profile, f.a, f.b)
				if err != nil {
					t.Fatalf("pre-call cold mount: %v", err)
				}
				qualification, err := ftlcheckpointdisplacedleadqualification.Qualify(f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
				if err != nil {
					t.Fatalf("pre-call qualification: %v", err)
				}
				wantLead := f.a[0]
				if selected == ftlcheckpointlayout.BankA {
					wantLead = f.b[0]
				}
				if qualification.LeadBlock != wantLead || qualification.DisplacedBank == selected {
					t.Fatalf("unexpected displaced lead qualification: %+v want lead=%d", qualification, wantLead)
				}
				latest, result, eraseErr := Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, cut)
				wantSnapshot, wantMedia, wantReceipt, wantErr := referenceErase(beforeSnapshot, beforeMedia, wantLead, cut)
				if eraseErr != wantErr {
					t.Fatalf("erase error=%v want=%v", eraseErr, wantErr)
				}
				if cut.Kind == nandblockerasecuts.AfterMedia && result.Erase.Acknowledged {
					t.Fatal("AfterMedia acknowledgement was invented")
				}
				if result.Qualification != qualification || !result.Attempted || result.Erase != wantReceipt {
					if result.Attempted && result.Erase.Block != wantLead {
						t.Fatalf("erase returned a receipt for the wrong block: got=%d want=%d", result.Erase.Block, wantLead)
					}
					t.Fatalf("result=%#v want qualification=%#v attempt=true receipt=%#v", result, qualification, wantReceipt)
				}
				gotSnapshot := latest.Snapshot()
				gotMedia, mediaErr := latest.ObserveMedia()
				if mediaErr != nil || !reflect.DeepEqual(gotSnapshot, wantSnapshot) || !reflect.DeepEqual(gotMedia, wantMedia) {
					t.Fatalf("erase changed wrong state: mediaerr=%v snapshot=%t map=%t pages=%t media=%t", mediaErr, reflect.DeepEqual(gotSnapshot, wantSnapshot), reflect.DeepEqual(gotSnapshot.Map, wantSnapshot.Map), reflect.DeepEqual(gotSnapshot.Pages, wantSnapshot.Pages), reflect.DeepEqual(gotMedia, wantMedia))
				}
				if !reflect.DeepEqual(f.device.Snapshot(), beforeSnapshot) {
					t.Fatal("erase changed caller's input device")
				}
				changed := changedMediaBlocks(beforeMedia, gotMedia)
				if cut.Kind == nandblockerasecuts.BeforeAccept {
					if len(changed) != 0 {
						t.Fatalf("BeforeAccept changed blocks: %v", changed)
					}
				} else if !reflect.DeepEqual(changed, []int{int(wantLead)}) {
					t.Fatalf("erase changed blocks=%v want only qualified lead %d", changed, wantLead)
				}

				mounted, mountErr := ftlcheckpointcapturedmount.Mount(gotMedia, f.metadata, f.profile, f.a, f.b)
				if mountErr != nil || mounted.Mounted.Authority.Generation != 2 || mounted.Mounted.Authority.Bank != uint8(selected) || mounted.Mounted.HasLast != beforeMount.Mounted.HasLast || !reflect.DeepEqual(mounted.Mounted.Last, beforeMount.Mounted.Last) || !reflect.DeepEqual(mounted.Mounted.Owners, beforeMount.Mounted.Owners) {
					t.Fatalf("cold mount after cut=%+v selected=%d err=%v", cut, mounted.Mounted.Authority, mountErr)
				}
			})
		}
	}
}

func referenceErase(before ftlnandrelocation.Snapshot, beforeMedia ftlnandrelocation.MediaObservation, block int64, cut ftlnandrelocation.EraseCut) (ftlnandrelocation.Snapshot, ftlnandrelocation.MediaObservation, ftlnandrelocation.EraseReceipt, error) {
	wantSnapshot := cloneSnapshot(before)
	wantMedia := cloneMedia(beforeMedia)
	if err := validReferenceCut(cut); err != nil {
		return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{}, err
	}
	if cut.Kind == nandblockerasecuts.BeforeAccept {
		return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{Block: block}, nil
	}
	changed := int64(0)
	if cut.Kind == nandblockerasecuts.AfterPrefix {
		changed = int64(cut.PrefixPages)
	} else if cut.Kind == nandblockerasecuts.AfterMedia || cut.Kind == nandblockerasecuts.Complete {
		changed = ppb
	}
	first := block * ppb
	for page := int64(0); page < changed; page++ {
		physical := first + page
		setErased(wantSnapshot.Pages[int(physical)].Bytes)
		wantSnapshot.Pages[int(physical)].Programmed = false
		setErased(wantMedia.Blocks[int(block)].Pages[int(page)].Bytes)
		wantMedia.Blocks[int(block)].Pages[int(page)].Programmed = false
	}
	if cut.Kind == nandblockerasecuts.AfterPrefix {
		wantMedia.Blocks[int(block)].IncompleteErase = true
		return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{Block: block}, nil
	}
	wantMedia.Blocks[int(block)].IncompleteErase = false
	wantMedia.Blocks[int(block)].CompletedErases++
	for page := int64(0); page < ppb; page++ {
		wantSnapshot.Map.PhysicalStatus[int(first+page)] = ftlpagemap.Free
	}
	return wantSnapshot, wantMedia, ftlnandrelocation.EraseReceipt{
		Block: block, Released: true, Acknowledged: cut.Kind == nandblockerasecuts.Complete,
	}, nil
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

func setErased(page []byte) {
	for index := range page {
		page[index] = 0xff
	}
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

func TestEraseInvalidCutIsLowerRefusalAfterQualification(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankB)
	before := f.device.Snapshot()
	badCut := ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int(ppb)}
	qualification, err := ftlcheckpointdisplacedleadqualification.Qualify(f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
	if err != nil {
		t.Fatalf("qualification: %v", err)
	}
	latest, result, eraseErr := Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, badCut)
	if eraseErr != nandblockerasecuts.ErrInvalidCut || result.Qualification != qualification || !result.Attempted || result.Erase != (ftlnandrelocation.EraseReceipt{}) {
		t.Fatalf("invalid cut result=%#v err=%v", result, eraseErr)
	}
	if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
		t.Fatal("invalid lower cut changed device")
	}
}

func TestEraseActiveEvacuationRefusalPrecedesInvalidCut(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankB)
	active, err := f.device.BeginEvacuation(0)
	if err != nil {
		t.Fatalf("begin evacuation on stale displaced lead: %v", err)
	}
	before := active.Snapshot()
	beforeMedia, err := active.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	beforeProgress, beforeActive := active.EvacuationProgress()
	if !beforeActive || beforeProgress.Block != 0 {
		t.Fatalf("evacuation fence not active on target lead: %+v active=%t", beforeProgress, beforeActive)
	}
	qualification, err := ftlcheckpointdisplacedleadqualification.Qualify(active, f.metadata, f.ledger, f.profile, f.a, f.b)
	if err != nil {
		t.Fatalf("active target still qualifies before lower refusal: %v", err)
	}
	badCut := ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int(ppb)}
	latest, result, eraseErr := Erase(active, f.metadata, f.ledger, f.profile, f.a, f.b, badCut)
	if eraseErr != ftlnandrelocation.ErrEvacuationActive {
		t.Fatalf("active evacuation must precede invalid cut: %v", eraseErr)
	}
	if result != (Result{Qualification: qualification, Attempted: true}) {
		t.Fatalf("active refusal result=%#v want retained qualification and attempted zero receipt", result)
	}
	gotMedia, err := latest.ObserveMedia()
	if err != nil || !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(gotMedia, beforeMedia) {
		t.Fatalf("active refusal changed media/map: err=%v", err)
	}
	gotProgress, gotActive := latest.EvacuationProgress()
	if !gotActive || gotProgress != beforeProgress || !reflect.DeepEqual(active.Snapshot(), before) {
		t.Fatalf("active refusal changed evacuation state: got=%+v active=%t want=%+v", gotProgress, gotActive, beforeProgress)
	}
}

func TestEraseQualificationRefusalsAreAtomic(t *testing.T) {
	t.Run("incomplete predecessor lead", func(t *testing.T) {
		f := makeFixture(t, ftlcheckpointlayout.BankA)
		lead := int64(1)
		f.device, _, _ = f.device.EraseBlock(lead, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
		before := f.device.Snapshot()
		latest, result, err := Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		if err != ftlmetadataslotreader.ErrIncompleteErase || result != (Result{}) {
			t.Fatalf("incomplete lead qualification refusal was bypassed: result=%#v err=%v", result, err)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("incomplete-lead qualification refusal changed device")
		}
	})

	t.Run("completed predecessor lead", func(t *testing.T) {
		f := makeFixture(t, ftlcheckpointlayout.BankA)
		lead := int64(1)
		f.device, _, _ = f.device.EraseBlock(lead, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		before := f.device.Snapshot()
		latest, result, err := Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		if err != ftlcheckpointdisplacedleadqualification.ErrLeadAlreadyErased || result != (Result{}) {
			t.Fatalf("completed lead result=%#v err=%v", result, err)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("completed-lead qualification refusal changed device")
		}
	})

	t.Run("advanced spent predecessor lead", func(t *testing.T) {
		f := makeFixture(t, ftlcheckpointlayout.BankA)
		lead := int64(1)
		f.device, _, _ = f.device.EraseBlock(lead, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		payload := bytes.Repeat([]byte{0x5a}, 53)
		f.device, _, _ = f.device.ProgramUnownedPage(lead, ppb-1, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		before := f.device.Snapshot()
		latest, result, err := Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		if err != ftlcheckpointdisplacedleadqualification.ErrPredecessorEraseAdvanced || result != (Result{}) {
			t.Fatalf("advanced lead result=%#v err=%v", result, err)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("advanced-lead qualification refusal changed device")
		}
	})

	t.Run("durable owner points into metadata", func(t *testing.T) {
		badRecord := testRecord()
		badRecord.Last.Mapping.Physical = 0
		badRecord.Last.Mapping.CompletedErases = 2
		badRecord.Owners = []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 0, PublicationSequence: 1, CompletedErases: 2}}
		f := makeFixtureWithRecord(t, ftlcheckpointlayout.BankA, badRecord)
		before := f.device.Snapshot()
		latest, result, err := Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		if !errors.Is(err, ftlterminalowner.ErrMetadataOwner) || result != (Result{}) {
			t.Fatalf("metadata owner result=%#v err=%v", result, err)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("durable-owner qualification refusal changed device")
		}
	})

	t.Run("retirement excludes metadata lead", func(t *testing.T) {
		f := makeFixture(t, ftlcheckpointlayout.BankB)
		ledger, err := ftlallocationretirement.New(phys, ppb, []int64{0})
		if err != nil {
			t.Fatal(err)
		}
		before := f.device.Snapshot()
		latest, result, eraseErr := Erase(f.device, f.metadata, ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		var excluded ftlmetadatafences.MetadataBlockExcluded
		if !errors.As(eraseErr, &excluded) || excluded.Block != 0 || result != (Result{}) {
			t.Fatalf("metadata retirement result=%#v err=%v", result, eraseErr)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("retirement qualification refusal changed device")
		}
	})

	t.Run("protected read refusal", func(t *testing.T) {
		f := makeFixture(t, ftlcheckpointlayout.BankA)
		profile, err := f.profile.MarkUnavailable(1)
		if err != nil {
			t.Fatal(err)
		}
		before := f.device.Snapshot()
		latest, result, eraseErr := Erase(f.device, f.metadata, f.ledger, profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		if !errors.Is(eraseErr, nandinservicereadfaults.ErrBlockUnavailable) || result != (Result{}) {
			t.Fatalf("protected read refusal result=%#v err=%v", result, eraseErr)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("protected-read qualification refusal changed device")
		}
	})

	t.Run("malformed partition", func(t *testing.T) {
		f := makeFixture(t, ftlcheckpointlayout.BankA)
		before := f.device.Snapshot()
		latest, result, err := Erase(f.device, f.metadata, f.ledger, f.profile, []int64{0, 0}, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
		if err != ftlcheckpointlayout.ErrBlockOrder || result != (Result{}) {
			t.Fatalf("malformed partition result=%#v err=%v", result, err)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) || !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("layout qualification refusal changed device")
		}
	})
}

func FuzzEraseDisplacedLeadCuts(f *testing.F) {
	for _, seed := range [][4]byte{
		{0, 0, byte(nandblockerasecuts.BeforeAccept), 0},
		{1, 1, byte(nandblockerasecuts.AfterPrefix), 0},
		{0, 7, byte(nandblockerasecuts.AfterPrefix), byte(ppb - 1)},
		{1, 0, byte(nandblockerasecuts.AfterMedia), 0},
		{0, 0, byte(nandblockerasecuts.Complete), 0},
		{1, 0, 255, 255},
	} {
		f.Add(seed[0], seed[1], seed[2], seed[3])
	}
	f.Fuzz(func(t *testing.T, selectedByte, modeByte, kindByte, prefixByte byte) {
		selected := ftlcheckpointlayout.Bank(selectedByte & 1)
		cut := ftlnandrelocation.EraseCut{}
		if modeByte&1 == 0 {
			cut.Kind = nandblockerasecuts.CutKind(kindByte % 4)
			if cut.Kind == nandblockerasecuts.AfterPrefix {
				cut.PrefixPages = int(prefixByte) % int(ppb)
			}
		} else {
			cut.Kind = nandblockerasecuts.CutKind(kindByte)
			cut.PrefixPages = int(int8(prefixByte))
		}
		f := makeFixture(t, selected)
		beforeSnapshot := f.device.Snapshot()
		beforeMedia, err := f.device.ObserveMedia()
		if err != nil {
			t.Fatal(err)
		}
		resultBefore, qualifyErr := ftlcheckpointdisplacedleadqualification.Qualify(f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
		if qualifyErr != nil {
			t.Fatalf("valid fuzz fixture did not qualify: %v", qualifyErr)
		}
		latest, result, eraseErr := Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, cut)
		wantSnapshot, wantMedia, wantReceipt, wantErr := referenceErase(beforeSnapshot, beforeMedia, resultBefore.LeadBlock, cut)
		if eraseErr != wantErr || !result.Attempted || result.Qualification != resultBefore || result.Erase != wantReceipt {
			t.Fatalf("cut=%+v result=%#v err=%v want receipt=%#v err=%v", cut, result, eraseErr, wantReceipt, wantErr)
		}
		gotSnapshot := latest.Snapshot()
		if !reflect.DeepEqual(gotSnapshot, wantSnapshot) {
			t.Fatalf("cut=%+v returned page map/media differs from independent model snapshot=%t map=%t pages=%t", cut, reflect.DeepEqual(gotSnapshot, wantSnapshot), reflect.DeepEqual(gotSnapshot.Map, wantSnapshot.Map), reflect.DeepEqual(gotSnapshot.Pages, wantSnapshot.Pages))
		}
		gotMedia, captureErr := latest.ObserveMedia()
		if captureErr != nil || !reflect.DeepEqual(gotMedia, wantMedia) {
			t.Fatalf("cut=%+v returned raw media mismatch: %v", cut, captureErr)
		}
		if !reflect.DeepEqual(f.device.Snapshot(), beforeSnapshot) {
			t.Fatal("fuzz erase mutated input device")
		}
	})
}
