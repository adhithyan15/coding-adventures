package ftlcheckpointdisplacedleadresumequalification

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointdisplacedleaderase "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-erase"
	ftlcheckpointdisplacedleadqualification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-qualification"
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
	t.Helper()
	return makeFixtureWithRecord(t, selected, testRecord(), 32)
}

func makeFixtureWithRecord(t testing.TB, selected ftlcheckpointlayout.Bank, record ftlcheckpointrecord.Record, ownerPhysical int64) fixture {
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
	ownerBlock, ownerPage := ownerPhysical/ppb, ownerPhysical%ppb
	if ownerBlock >= 4 { // Reserved checkpoint slots are programmed by publish below.
		device, _, err = device.ProgramUnownedPage(ownerBlock, ownerPage, bytes.Repeat([]byte{0x37}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatalf("seed durable owner data: %v", err)
		}
	}
	area, err := ftlcheckpointlayout.New(metadata, a, b)
	if err != nil {
		t.Fatal(err)
	}
	old := ftlcheckpointlayout.BankA
	if selected == ftlcheckpointlayout.BankA {
		old = ftlcheckpointlayout.BankB
	}
	if len(record.Owners) != 1 {
		t.Fatalf("fixture requires one owner, got %d", len(record.Owners))
	}
	record.Owners[0].Physical = ownerPhysical
	record.Last.Mapping.Physical = ownerPhysical
	record.Last.Mapping.CompletedErases = uint64(counts[int(ownerBlock)])
	record.Owners[0].CompletedErases = uint64(counts[int(ownerBlock)])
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

func makeVersionOneFixture(t testing.TB, selected ftlcheckpointlayout.Bank) fixture {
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
	device, _, err = device.ProgramUnownedPage(4, 0, bytes.Repeat([]byte{0x37}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	a, b := []int64{0, 2}, []int64{1, 3}
	area, err := ftlcheckpointlayout.New(metadata, a, b)
	if err != nil {
		t.Fatal(err)
	}
	record := testRecord()
	record.Last.Mapping.CompletedErases = 0
	record.Owners[0].CompletedErases = 0
	device = publish(t, device, area, selected, 1, record, nil)
	return fixture{device: device, metadata: metadata, ledger: ledger, profile: profile, a: a, b: b, selected: selected}
}

func TestQualifyWarmZeroDeviceAndVersionOneRefusals(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	got, err := QualifyWarm(ftlnandrelocation.Device{}, f.metadata, f.ledger, f.profile, f.a, f.b)
	if !errors.Is(err, ftlpagemap.ErrInvalidGeometry) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
		t.Fatalf("zero device = %+v/%v", got, err)
	}
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		f := makeVersionOneFixture(t, selected)
		before := f.device.Snapshot()
		got, err := QualifyWarm(f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
		if !errors.Is(err, ftlcheckpointdisplacedleadqualification.ErrSelectedAuthorityNotVersionTwo) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
			t.Fatalf("version-one selected=%d = %+v/%v", selected, got, err)
		}
		if !reflect.DeepEqual(f.device.Snapshot(), before) {
			t.Fatal("version-one refusal changed device")
		}
	}
}

func testRecord() ftlcheckpointrecord.Record {
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 32, CompletedErases: 4}
	last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: mapping}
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

func resume(t testing.TB, f fixture, prefix int) (ftlnandrelocation.Device, int64) {
	t.Helper()
	lead := f.a[0]
	if f.selected == ftlcheckpointlayout.BankA {
		lead = f.b[0]
	}
	latest, _, err := ftlcheckpointdisplacedleaderase.Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b,
		ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
	if err != nil {
		t.Fatalf("initial prefix %d: %v", prefix, err)
	}
	return latest, lead
}

func TestQualifyWarmEveryPrefixBothOrientations(t *testing.T) {
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		for prefix := 0; prefix < int(ppb); prefix++ {
			t.Run(testName(selected, prefix), func(t *testing.T) {
				f := makeFixture(t, selected)
				lead := f.a[0]
				if selected == ftlcheckpointlayout.BankA {
					lead = f.b[0]
				}
				initialMedia, err := f.device.ObserveMedia()
				if err != nil {
					t.Fatal(err)
				}
				programmedPrefix := 0
				for _, page := range initialMedia.Blocks[int(lead)].Pages {
					if !page.Programmed {
						break
					}
					programmedPrefix++
				}
				if programmedPrefix < 2 || programmedPrefix >= int(ppb) {
					t.Fatalf("fixture checkpoint lead extent=%d; want at least two programmed slots and a free suffix", programmedPrefix)
				}
				latest, gotLead := resume(t, f, prefix)
				if gotLead != lead {
					t.Fatalf("resume lead=%d want=%d", gotLead, lead)
				}
				before := latest.Snapshot()
				beforeMedia, err := latest.ObserveMedia()
				if err != nil {
					t.Fatal(err)
				}
				beforeRoles, err := latest.ObserveReclamation()
				if err != nil {
					t.Fatal(err)
				}
				got, err := QualifyWarm(latest, f.metadata, f.ledger, f.profile, f.a, f.b)
				if err != nil {
					t.Fatalf("QualifyWarm prefix %d: %v", prefix, err)
				}
				wantBank := ftlcheckpointlayout.BankA
				if selected == ftlcheckpointlayout.BankA {
					wantBank = ftlcheckpointlayout.BankB
				}
				want := ftlcheckpointdisplacedleadqualification.Result{
					SuccessorBank: selected, SuccessorGeneration: 2, DisplacedBank: wantBank,
					DisplacedGeneration: 1, LeadBlock: lead, PriorCompletedErases: beforeMedia.Blocks[int(lead)].CompletedErases,
				}
				if got != want {
					t.Fatalf("qualification=%+v want=%+v", got, want)
				}
				after := latest.Snapshot()
				afterMedia, _ := latest.ObserveMedia()
				afterRoles, _ := latest.ObserveReclamation()
				if !reflect.DeepEqual(after, before) || !reflect.DeepEqual(afterMedia, beforeMedia) || !reflect.DeepEqual(afterRoles, beforeRoles) {
					t.Fatal("warm qualification changed device state")
				}
				block := beforeMedia.Blocks[int(lead)]
				if !block.IncompleteErase || block.CompletedErases != want.PriorCompletedErases {
					t.Fatalf("target progress=%+v", block)
				}
				first := int(lead * ppb)
				stale := false
				for _, status := range before.Map.PhysicalStatus[first : first+int(ppb)] {
					if status == ftlpagemap.Stale {
						stale = true
					}
				}
				if prefix == programmedPrefix {
					for page, state := range block.Pages {
						if state.Programmed {
							t.Fatalf("prefix %d left a programmed marker at lead page %d", prefix, page)
						}
					}
					if !stale {
						t.Fatalf("all markers cleared at prefix %d but the retained role map lost its stale witness", prefix)
					}
				}
				if !stale {
					t.Fatal("warm page map lost all stale lead roles")
				}
			})
		}
	}
}

func TestWarmStableCompleteAndAdvancedLeadRefusals(t *testing.T) {
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(testName(selected, -1), func(t *testing.T) {
			f := makeFixture(t, selected)
			before := f.device.Snapshot()
			if got, err := QualifyWarm(f.device, f.metadata, f.ledger, f.profile, f.a, f.b); !errors.Is(err, ErrLeadNotInterrupted) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
				t.Fatalf("stable warm qualification=%+v/%v", got, err)
			}
			if !reflect.DeepEqual(f.device.Snapshot(), before) {
				t.Fatal("stable refusal changed device")
			}
			for _, cut := range []nandblockerasecuts.CutKind{nandblockerasecuts.AfterMedia, nandblockerasecuts.Complete} {
				f := makeFixture(t, selected)
				latest, _, err := ftlcheckpointdisplacedleaderase.Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: cut})
				if err != nil {
					t.Fatalf("complete cut %d: %v", cut, err)
				}
				before := latest.Snapshot()
				got, err := QualifyWarm(latest, f.metadata, f.ledger, f.profile, f.a, f.b)
				if !errors.Is(err, ftlcheckpointdisplacedleadqualification.ErrLeadAlreadyErased) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
					t.Fatalf("completed cut %d = %+v/%v", cut, got, err)
				}
				if !reflect.DeepEqual(latest.Snapshot(), before) {
					t.Fatal("completed refusal changed device")
				}
			}
			latest, _, err := ftlcheckpointdisplacedleaderase.Erase(f.device, f.metadata, f.ledger, f.profile, f.a, f.b, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
			if err != nil {
				t.Fatal(err)
			}
			lead := f.a[0]
			if selected == ftlcheckpointlayout.BankA {
				lead = f.b[0]
			}
			latest, _, err = latest.ProgramUnownedPage(lead, 1, bytes.Repeat([]byte{0x5a}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if err != nil {
				t.Fatal(err)
			}
			before = latest.Snapshot()
			got, err := QualifyWarm(latest, f.metadata, f.ledger, f.profile, f.a, f.b)
			if !errors.Is(err, ftlcheckpointdisplacedleadqualification.ErrPredecessorEraseAdvanced) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
				t.Fatalf("advanced nonblank = %+v/%v", got, err)
			}
			if !reflect.DeepEqual(latest.Snapshot(), before) {
				t.Fatal("advanced refusal changed device")
			}
		})
	}
}

func TestWarmPreservesDurableAndLiveOwnerAndRetirementRefusalOrder(t *testing.T) {
	// The selected successor's checked owner record is itself forbidden in a
	// reserved checkpoint block. Build the raw interrupted lead directly so
	// the warm qualifier reaches its durable-owner gate.
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(testName(selected, -2), func(t *testing.T) {
			record := testRecord()
			record.Owners[0].Physical = 0
			record.Last.Mapping.Physical = 0
			f := makeFixtureWithRecord(t, selected, record, 0)
			lead := f.a[0]
			if selected == ftlcheckpointlayout.BankA {
				lead = f.b[0]
			}
			latest, _, err := f.device.EraseBlock(lead, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
			if err != nil {
				t.Fatal(err)
			}
			before := latest.Snapshot()
			got, err := QualifyWarm(latest, f.metadata, f.ledger, f.profile, f.a, f.b)
			if !errors.Is(err, ftlterminalowner.ErrMetadataOwner) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
				t.Fatalf("durable reserved owner = %+v/%v", got, err)
			}
			if !reflect.DeepEqual(latest.Snapshot(), before) {
				t.Fatal("durable owner refusal changed device")
			}
		})
	}

	f := makeFixture(t, ftlcheckpointlayout.BankA)
	latest, _ := resume(t, f, 2)
	// Program a non-checkpoint stale page in another reserved block, then
	// reconstruct the same media with that exact page mapped Live.
	latest, _, err := latest.ProgramUnownedPage(3, 7, bytes.Repeat([]byte{0x4a}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	media, err := latest.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	snapshot := latest.Snapshot().Map
	snapshot.LogicalToPhysical[1] = 31
	snapshot.PhysicalStatus[31] = ftlpagemap.Live
	latest, err = ftlnandrelocation.RestoreWithInterruptedErases(media, snapshot)
	if err != nil {
		t.Fatalf("restore retained live owner fixture: %v", err)
	}
	before := latest.Snapshot()
	got, err := QualifyWarm(latest, f.metadata, f.ledger, f.profile, f.a, f.b)
	var ownerFailure ftlmetadatadevice.MetadataBlockHasOwners
	if !errors.As(err, &ownerFailure) || ownerFailure.Block != 3 || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
		t.Fatalf("live reserved owner = %+v/%v, want block 3", got, err)
	}
	if !reflect.DeepEqual(latest.Snapshot(), before) {
		t.Fatal("live owner refusal changed device")
	}

	f = makeFixture(t, ftlcheckpointlayout.BankB)
	latest, _ = resume(t, f, 3)
	retiring, err := f.ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	before = latest.Snapshot()
	got, err = QualifyWarm(latest, f.metadata, retiring, f.profile, f.a, f.b)
	if !errors.Is(err, ftlmetadatafences.ErrMetadataBlockExcluded) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
		t.Fatalf("retirement fence = %+v/%v", got, err)
	}
	if !reflect.DeepEqual(latest.Snapshot(), before) {
		t.Fatal("retirement refusal changed device")
	}
}

func TestWarmPreservesReadAndMountWearErrors(t *testing.T) {
	for _, selected := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		f := makeFixture(t, selected)
		latest, _ := resume(t, f, 2)
		blocked := 0
		if selected == ftlcheckpointlayout.BankA {
			blocked = 0
		} else {
			blocked = 1
		}
		profile, err := f.profile.MarkUnavailable(blocked)
		if err != nil {
			t.Fatal(err)
		}
		before := latest.Snapshot()
		got, err := QualifyWarm(latest, f.metadata, f.ledger, profile, f.a, f.b)
		wantReadErr := error(nandinservicereadfaults.ErrBlockUnavailable)
		if selected == ftlcheckpointlayout.BankB {
			// Selection defers the first incomplete A error, then preserves it
			// when the selected B read fails.
			wantReadErr = ftlmetadataslotreader.ErrIncompleteErase
		}
		if !errors.Is(err, wantReadErr) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
			t.Fatalf("selected read fault=%+v/%v want %v", got, err, wantReadErr)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) {
			t.Fatal("read-fault refusal changed device")
		}

		f = makeFixture(t, selected)
		latest, _ = resume(t, f, 1)
		media, err := latest.ObserveMedia()
		if err != nil {
			t.Fatal(err)
		}
		lead := f.a[0]
		if selected == ftlcheckpointlayout.BankA {
			lead = f.b[0]
		}
		media.Blocks[int(lead)].CompletedErases++
		latest, err = ftlnandrelocation.RestoreWithInterruptedErases(media, latest.Snapshot().Map)
		if err != nil {
			t.Fatalf("restore altered-wear map: %v", err)
		}
		before = latest.Snapshot()
		got, err = QualifyWarm(latest, f.metadata, f.ledger, f.profile, f.a, f.b)
		if !errors.Is(err, ftlmetadataslotreader.ErrIncompleteErase) || !reflect.DeepEqual(got, ftlcheckpointdisplacedleadqualification.Result{}) {
			t.Fatalf("mount lead wear refusal=%+v/%v", got, err)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) {
			t.Fatal("wear refusal changed device")
		}
	}
}

func FuzzQualifyWarmDecisionMatrix(f *testing.F) {
	for _, seed := range [][]byte{{0, 0}, {0, 7}, {1, 0}, {1, 7}, {2, 3}, {3, 4}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) == 0 {
			return
		}
		selected := ftlcheckpointlayout.Bank(input[0] & 1)
		prefix := int(input[len(input)-1] % byte(ppb))
		fixture := makeFixture(t, selected)
		latest, lead := resume(t, fixture, prefix)
		before := latest.Snapshot()
		got, err := QualifyWarm(latest, fixture.metadata, fixture.ledger, fixture.profile, fixture.a, fixture.b)
		if err != nil {
			t.Fatalf("guided prefix=%d: %v", prefix, err)
		}
		wantBank := ftlcheckpointlayout.BankA
		if selected == ftlcheckpointlayout.BankA {
			wantBank = ftlcheckpointlayout.BankB
		}
		media, err := latest.ObserveMedia()
		if err != nil {
			t.Fatal(err)
		}
		want := ftlcheckpointdisplacedleadqualification.Result{
			SuccessorBank: selected, SuccessorGeneration: 2, DisplacedBank: wantBank,
			DisplacedGeneration: 1, LeadBlock: lead, PriorCompletedErases: media.Blocks[int(lead)].CompletedErases,
		}
		if got != want {
			t.Fatalf("guided got=%+v want=%+v", got, want)
		}
		if !reflect.DeepEqual(latest.Snapshot(), before) {
			t.Fatal("guided qualification changed device")
		}
	})
}

func testName(selected ftlcheckpointlayout.Bank, prefix int) string {
	return fmt.Sprintf("selected-%d-prefix-%d", selected, prefix)
}
