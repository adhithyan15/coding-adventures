package ftlcheckpointdisplacedleadqualification

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointcapturedmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-captured-mount"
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
	return makeFixtureConfigured(t, selected, testRecord(), 1, 2, 1, 0, -1)
}

func makeFixtureWithRecord(t testing.TB, selected ftlcheckpointlayout.Bank, record ftlcheckpointrecord.Record) fixture {
	return makeFixtureConfigured(t, selected, record, 1, 2, 1, 0, -1)
}

func makeFixtureConfigured(t testing.TB, selected ftlcheckpointlayout.Bank, record ftlcheckpointrecord.Record, oldGeneration, successorGeneration, predecessorGeneration uint64, wearDelta int64, leadWear int) fixture {
	t.Helper()
	d, err := ftlnandrelocation.NewWithEraseBlocks(8, phys, 53, ppb, 10)
	if err != nil {
		t.Fatal(err)
	}
	// Give metadata blocks distinct wear. The fixture can raise the displaced
	// lead to the exact device ceiling without changing other block histories.
	counts := []int{2, 1, 4, 3, 4, 0, 0, 0}
	old := ftlcheckpointlayout.BankA
	if selected == ftlcheckpointlayout.BankA {
		old = ftlcheckpointlayout.BankB
	}
	lead := 0
	if old == ftlcheckpointlayout.BankB {
		lead = 1
	}
	if leadWear >= 0 {
		counts[lead] = leadWear
	}
	for block, count := range counts {
		for n := 0; n < count; n++ {
			d, _, err = d.ProgramUnownedPage(int64(block), 0, bytes.Repeat([]byte{0x11}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if err != nil {
				t.Fatal(err)
			}
			next, receipt, eraseErr := d.EraseBlock(int64(block), nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
			err = eraseErr
			if err != nil || !receipt.Acknowledged {
				t.Fatalf("seed wear: %v %#v", err, receipt)
			}
			d = next
		}
	}
	var dataErr error
	d, _, dataErr = d.ProgramUnownedPage(4, 0, bytes.Repeat([]byte{0x37}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if dataErr != nil {
		t.Fatal(dataErr)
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
	area, err := ftlcheckpointlayout.New(metadata, a, b)
	if err != nil {
		t.Fatal(err)
	}
	d = publish(t, d, area, old, oldGeneration, record, nil)
	media, err := d.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	leadBlock := a[0]
	if old == ftlcheckpointlayout.BankB {
		leadBlock = b[0]
	}
	recordedWear := media.Blocks[int(leadBlock)].CompletedErases
	if wearDelta < 0 && uint64(-wearDelta) > recordedWear {
		t.Fatal("invalid negative fixture wear delta")
	}
	if wearDelta >= 0 {
		recordedWear += uint64(wearDelta)
	} else {
		recordedWear -= uint64(-wearDelta)
	}
	predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: predecessorGeneration, LeadErases: recordedWear}
	d = publish(t, d, area, selected, successorGeneration, record, &predecessor)
	return fixture{device: d, metadata: metadata, ledger: ledger, profile: profile, a: a, b: b, selected: selected}
}

func testRecord() ftlcheckpointrecord.Record {
	m := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 32, CompletedErases: 4}
	return ftlcheckpointrecord.Record{LogicalPages: 8, PhysicalPages: 64, Last: ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: m}, HasLast: true, Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 32, PublicationSequence: 1, CompletedErases: 4}}}
}
func publish(t testing.TB, d ftlnandrelocation.Device, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, record ftlcheckpointrecord.Record, pred *ftlcheckpointbankpublicationplan.Predecessor) ftlnandrelocation.Device {
	return publishWithCut(t, d, area, bank, generation, record, pred, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
}
func publishWithCut(t testing.TB, d ftlnandrelocation.Device, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, record ftlcheckpointrecord.Record, pred *ftlcheckpointbankpublicationplan.Predecessor, finalCut nandpageprogramcuts.Cut) ftlnandrelocation.Device {
	t.Helper()
	var p ftlcheckpointbankpublicationplan.Plan
	var err error
	if pred == nil {
		p, err = ftlcheckpointbankpublicationplan.Compose(area, bank, generation, record, 0)
	} else {
		p, err = ftlcheckpointbankpublicationplan.ComposeSuccessor(area, bank, generation, record, 0, *pred)
	}
	if err != nil {
		t.Fatal(err)
	}
	for index, w := range p.Writes {
		cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}
		if index == len(p.Writes)-1 {
			cut = finalCut
		}
		next, r, e := d.ProgramUnownedPage(w.Slot.Block, w.Slot.Page, w.Payload[:], cut)
		if e != nil || !r.Programmed || (index != len(p.Writes)-1 && !r.Acknowledged) {
			t.Fatalf("publish slot=%+v receipt=%+v err=%v", w.Slot, r, e)
		}
		if index == len(p.Writes)-1 && finalCut.Kind == nandpageprogramcuts.Complete && !r.Acknowledged {
			t.Fatalf("final publish was not acknowledged: %+v", r)
		}
		if index == len(p.Writes)-1 && finalCut.Kind == nandpageprogramcuts.AfterMedia && r.Acknowledged {
			t.Fatalf("lost-ack final publication acknowledged unexpectedly: %+v", r)
		}
		d = next
	}
	return d
}
func result(t *testing.T, f fixture) (Result, error) {
	t.Helper()
	return qualifyReadOnly(t, f.device, f.metadata, f.ledger, f.profile, f.a, f.b)
}

func qualifyReadOnly(t *testing.T, device ftlnandrelocation.Device, metadata ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger, profile nandinservicereadfaults.Profile, bankA, bankB []int64) (Result, error) {
	t.Helper()
	before, beforeErr := device.ObserveMedia()
	got, callErr := Qualify(device, metadata, ledger, profile, bankA, bankB)
	after, afterErr := device.ObserveMedia()
	if beforeErr != nil || afterErr != nil {
		if beforeErr != afterErr {
			t.Fatalf("media observation error changed across qualification: before=%v after=%v", beforeErr, afterErr)
		}
	} else if !reflect.DeepEqual(before, after) {
		t.Fatal("qualification changed live media")
	}
	return got, callErr
}
func TestQualifyBothBankOrientationsUsesExactCandidateAndIsReadOnly(t *testing.T) {
	for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(string(rune('A'+bank)), func(t *testing.T) {
			f := makeFixture(t, bank)
			before, err := f.device.ObserveMedia()
			if err != nil {
				t.Fatal(err)
			}
			got, err := result(t, f)
			if err != nil {
				t.Fatal(err)
			}
			wantDisplaced := ftlcheckpointlayout.BankA
			if bank == ftlcheckpointlayout.BankA {
				wantDisplaced = ftlcheckpointlayout.BankB
			}
			if got.SuccessorBank != bank || got.SuccessorGeneration != 2 || got.DisplacedBank != wantDisplaced || got.DisplacedGeneration != 1 || got.LeadBlock != []int64{0, 1}[wantDisplaced] || got.PriorCompletedErases != before.Blocks[int(got.LeadBlock)].CompletedErases {
				t.Fatalf("result=%+v", got)
			}
			after, _ := f.device.ObserveMedia()
			if !reflect.DeepEqual(before, after) {
				t.Fatal("qualification changed the live device")
			}
		})
	}
}

func TestCandidateFixtureHasIndependentLeadWear(t *testing.T) {
	for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		f := makeFixture(t, bank)
		media, err := f.device.ObserveMedia()
		if err != nil {
			t.Fatal(err)
		}
		lead := int64(0)
		if bank == ftlcheckpointlayout.BankA {
			lead = 1
		}
		if media.Blocks[int(lead)].CompletedErases == 0 {
			t.Fatalf("fixture lead %d has no wear evidence", lead)
		}
		got, err := result(t, f)
		if err != nil || got.LeadBlock != lead {
			t.Fatalf("model lead=%d result=%+v err=%v", lead, got, err)
		}
	}
}

func TestQualifyRefusalOrderAndZeroResults(t *testing.T) {
	for _, successor := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		lead := int64(1)
		if successor == ftlcheckpointlayout.BankB {
			lead = 0
		}
		for prefix := 0; prefix < int(ppb); prefix++ {
			f := makeFixture(t, successor)
			f.device, _, _ = f.device.EraseBlock(lead, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
			media, captureErr := f.device.ObserveMedia()
			if captureErr != nil {
				t.Fatal(captureErr)
			}
			mounted, mountErr := ftlcheckpointcapturedmount.Mount(media, f.metadata, f.profile, f.a, f.b)
			if mountErr != nil || mounted.Mounted.Authority.Generation != 2 {
				t.Fatalf("successor was not selected after partial prefix=%d: %+v %v", prefix, mounted.Mounted.Authority, mountErr)
			}
			before := media
			got, err := result(t, f)
			if err != ftlmetadataslotreader.ErrIncompleteErase || got != (Result{}) {
				t.Fatalf("successor=%v prefix=%d partial lead result=%+v err=%v", successor, prefix, got, err)
			}
			after, _ := f.device.ObserveMedia()
			if !reflect.DeepEqual(before, after) {
				t.Fatalf("refusal changed device successor=%v prefix=%d", successor, prefix)
			}
		}
	}
}

func TestQualifyVersionsAndSelectedAuthorityPrecedence(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	// Invalid ledger geometry is not reached until after a selected v2 exists.
	bad := ftlallocationretirement.Ledger{}
	got, err := qualifyReadOnly(t, f.device, f.metadata, bad, f.profile, f.a, f.b)
	if !errors.Is(err, ftlallocationretirement.ErrUnconfigured) || got != (Result{}) {
		t.Fatalf("result=%+v err=%v", got, err)
	}
}

func TestQualifyCompletedAndAdvancedLeadWearBranches(t *testing.T) {
	for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		base := makeFixture(t, bank)
		lead := int64(0)
		if bank == ftlcheckpointlayout.BankA {
			lead = 1
		}
		completed, receipt, err := base.device.EraseBlock(lead, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		if err != nil || !receipt.Released || !receipt.Acknowledged {
			t.Fatalf("complete lead erase: %#v %v", receipt, err)
		}
		base.device = completed
		got, err := result(t, base)
		if err != ErrLeadAlreadyErased || got != (Result{}) {
			t.Fatalf("fully erased lead: %+v %v", got, err)
		}

		base = makeFixture(t, bank)
		completed, receipt, err = base.device.EraseBlock(lead, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		if err != nil || !receipt.Acknowledged {
			t.Fatalf("advanced lead erase: %#v %v", receipt, err)
		}
		base.device, _, err = completed.ProgramUnownedPage(lead, 7, bytes.Repeat([]byte{0x5a}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		got, err = result(t, base)
		if err != ErrPredecessorEraseAdvanced || got != (Result{}) {
			t.Fatalf("spent advanced lead: %+v %v", got, err)
		}
	}
}

func TestQualifyRejectsSelectedDurableOwnersAndRetirementFences(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	// Encode a consistent durable owner that points into reserved metadata.
	badRecord := testRecord()
	badRecord.Last.Mapping.Physical = 0
	badRecord.Last.Mapping.CompletedErases = 2
	badRecord.Owners = []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 0, PublicationSequence: 1, CompletedErases: 2}}
	ownerFixture := makeFixtureWithRecord(t, ftlcheckpointlayout.BankA, badRecord)
	got, ownerErr := result(t, ownerFixture)
	if !errors.Is(ownerErr, ftlterminalowner.ErrMetadataOwner) || got != (Result{}) {
		t.Fatalf("durable metadata owner result=%+v err=%v", got, ownerErr)
	}

	for _, status := range []ftlallocationretirement.Status{ftlallocationretirement.FactoryBad, ftlallocationretirement.Draining, ftlallocationretirement.Retired} {
		ledger := f.ledger
		var err error
		switch status {
		case ftlallocationretirement.FactoryBad:
			ledger, err = ftlallocationretirement.New(phys, ppb, []int64{0})
		case ftlallocationretirement.Draining:
			ledger, err = ledger.BeginRetirement(0)
		case ftlallocationretirement.Retired:
			ledger, err = ledger.BeginRetirement(0)
			if err == nil {
				ledger, err = ledger.CompleteRetirement(0, ftlallocationretirement.Occupancy{})
			}
		}
		if err != nil {
			t.Fatal(err)
		}
		before, _ := f.device.ObserveMedia()
		got, qualifyErr := qualifyReadOnly(t, f.device, f.metadata, ledger, f.profile, f.a, f.b)
		after, _ := f.device.ObserveMedia()
		if !reflect.DeepEqual(before, after) {
			t.Fatalf("retirement refusal mutated media for status %v", status)
		}
		if !errors.Is(qualifyErr, ftlmetadatafences.ErrMetadataBlockExcluded) || got != (Result{}) {
			t.Fatalf("status %v result=%+v err=%v", status, got, qualifyErr)
		}
	}
}

type fuzzExpected uint8

const (
	fuzzSuccess fuzzExpected = iota
	fuzzReadRefusal
	fuzzMetadataFence
	fuzzDurableMetadataOwner
	fuzzIncomplete
	fuzzAbsent
	fuzzAlreadyErased
	fuzzAdvancedSpent
	fuzzGenerationMismatch
	fuzzWearMismatch
	fuzzEraseLimit
	fuzzNotVersionTwo
	fuzzLiveMetadataOwner
)

type fuzzCase struct {
	fixture fixture
	profile nandinservicereadfaults.Profile
	ledger  ftlallocationretirement.Ledger
	want    fuzzExpected
}

func FuzzQualifyDecisionMatrix(f *testing.F) {
	f.Add(byte(0), byte(0), byte(0))
	f.Add(byte(1), byte(0), byte(0))
	f.Add(byte(2), byte(1), byte(0))
	f.Add(byte(4), byte(1), byte(0))
	f.Add(byte(10), byte(0), byte(0))
	f.Add(byte(13), byte(1), byte(0))
	f.Add(byte(0x80), byte(0), byte(0))
	f.Add(byte(0x8a), byte(1), byte(10))
	f.Add(byte(0x81), byte(0), byte(127))
	var matrix [2][]fuzzCase
	for orientation := 0; orientation < 2; orientation++ {
		selected := ftlcheckpointlayout.Bank(orientation)
		base := makeFixture(f, selected)
		cases := []fuzzCase{{fixture: base, profile: base.profile, ledger: base.ledger, want: fuzzSuccess}}
		selectedLead := 0
		displacedLead := 1
		if selected == ftlcheckpointlayout.BankB {
			selectedLead, displacedLead = 1, 0
		}
		selectedFault, _ := base.profile.MarkUnavailable(selectedLead)
		cases = append(cases, fuzzCase{fixture: base, profile: selectedFault, ledger: base.ledger, want: fuzzReadRefusal})
		candidateFault, _ := base.profile.MarkUnavailable(displacedLead)
		cases = append(cases, fuzzCase{fixture: base, profile: candidateFault, ledger: base.ledger, want: fuzzReadRefusal})
		unrelated, _ := base.profile.MarkUnavailable(7)
		cases = append(cases, fuzzCase{fixture: base, profile: unrelated, ledger: base.ledger, want: fuzzSuccess})

		fence := base.ledger
		if selected == ftlcheckpointlayout.BankA {
			fence, _ = fence.BeginRetirement(0)
		} else {
			fence, _ = fence.BeginRetirement(1)
		}
		cases = append(cases, fuzzCase{fixture: base, profile: base.profile, ledger: fence, want: fuzzMetadataFence})
		badRecord := testRecord()
		badRecord.Last.Mapping.Physical = 0
		badRecord.Last.Mapping.CompletedErases = 2
		badRecord.Owners = []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 0, PublicationSequence: 1, CompletedErases: 2}}
		owner := makeFixtureWithRecord(f, selected, badRecord)
		cases = append(cases, fuzzCase{fixture: owner, profile: owner.profile, ledger: owner.ledger, want: fuzzDurableMetadataOwner})

		incomplete := base
		incomplete.device, _, _ = incomplete.device.EraseBlock(int64(displacedLead), nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
		cases = append(cases, fuzzCase{fixture: incomplete, profile: incomplete.profile, ledger: incomplete.ledger, want: fuzzIncomplete})
		complete := base
		complete.device, _, _ = complete.device.EraseBlock(int64(displacedLead), nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		cases = append(cases, fuzzCase{fixture: complete, profile: complete.profile, ledger: complete.ledger, want: fuzzAlreadyErased})
		spent := base
		spent.device, _, _ = spent.device.EraseBlock(int64(displacedLead), nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		spent.device, _, _ = spent.device.ProgramUnownedPage(int64(displacedLead), 7, bytes.Repeat([]byte{0x5a}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		cases = append(cases, fuzzCase{fixture: spent, profile: spent.profile, ledger: spent.ledger, want: fuzzAdvancedSpent})
		wrongGen := makeFixtureConfigured(f, selected, testRecord(), 1, 4, 3, 0, -1)
		cases = append(cases, fuzzCase{fixture: wrongGen, profile: wrongGen.profile, ledger: wrongGen.ledger, want: fuzzGenerationMismatch})
		wrongWear := makeFixtureConfigured(f, selected, testRecord(), 1, 2, 1, 1, -1)
		cases = append(cases, fuzzCase{fixture: wrongWear, profile: wrongWear.profile, ledger: wrongWear.ledger, want: fuzzWearMismatch})
		limit := makeFixtureConfigured(f, selected, testRecord(), 1, 2, 1, 0, 10)
		cases = append(cases, fuzzCase{fixture: limit, profile: limit.profile, ledger: limit.ledger, want: fuzzEraseLimit})
		v1 := base
		v1.device, _, _ = v1.device.EraseBlock(int64(selectedLead), nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
		cases = append(cases, fuzzCase{fixture: v1, profile: v1.profile, ledger: v1.ledger, want: fuzzNotVersionTwo})
		absent := makeAbsentFixture(f, selected)
		cases = append(cases, fuzzCase{fixture: absent, profile: absent.profile, ledger: absent.ledger, want: fuzzAbsent})
		live := makeLiveMetadataOwnerFixture(f, selected)
		cases = append(cases, fuzzCase{fixture: live, profile: live.profile, ledger: live.ledger, want: fuzzLiveMetadataOwner})
		matrix[orientation] = cases
		for index := range cases {
			f.Add(byte(index), byte(orientation), byte(0))
		}
	}
	f.Fuzz(func(t *testing.T, scenario, orientation, claimInput byte) {
		if scenario&0x80 != 0 {
			selected := ftlcheckpointlayout.Bank(orientation % 2)
			observed := int(scenario&0x7f) % 11
			claimed := uint64(claimInput & 0x7f)
			generated := makeFixtureConfigured(t, selected, testRecord(), 1, 2, 1, int64(claimed)-int64(observed), observed)
			before, err := generated.device.ObserveMedia()
			if err != nil {
				t.Fatal(err)
			}
			lead := 0
			if selected == ftlcheckpointlayout.BankA {
				lead = 1
			}
			if before.Blocks[lead].CompletedErases != uint64(observed) {
				t.Fatalf("generated observation=%d actual=%d", observed, before.Blocks[lead].CompletedErases)
			}
			got, callErr := result(t, generated)
			if claimed != uint64(observed) {
				if callErr != ErrPredecessorLeadWearMismatch || got != (Result{}) {
					t.Fatalf("generated mismatch observed=%d claimed=%d result=%+v err=%v", observed, claimed, got, callErr)
				}
			} else if observed == 10 {
				if callErr != nandblockerasecuts.ErrEraseLimit || got != (Result{}) {
					t.Fatalf("generated ceiling result=%+v err=%v", got, callErr)
				}
			} else if callErr != nil || got.PriorCompletedErases != uint64(observed) {
				t.Fatalf("generated match observed=%d result=%+v err=%v", observed, got, callErr)
			}
			after, err := generated.device.ObserveMedia()
			if err != nil || !reflect.DeepEqual(before, after) {
				t.Fatalf("generated path mutated media err=%v", err)
			}
			return
		}
		cases := matrix[int(orientation)%len(matrix)]
		input := cases[int(scenario)%len(cases)]
		before, err := input.fixture.device.ObserveMedia()
		if err != nil {
			t.Fatal(err)
		}
		got, callErr := Qualify(input.fixture.device, input.fixture.metadata, input.ledger, input.profile, input.fixture.a, input.fixture.b)
		if got != (Result{}) && callErr != nil {
			t.Fatalf("refusal leaked result: %+v: %v", got, callErr)
		}
		switch input.want {
		case fuzzSuccess:
			if callErr != nil || got.SuccessorBank != input.fixture.selected || got.SuccessorGeneration != 2 || got.DisplacedGeneration != 1 {
				t.Fatalf("success model got=%+v err=%v", got, callErr)
			}
		case fuzzReadRefusal:
			if !errors.Is(callErr, nandinservicereadfaults.ErrBlockUnavailable) {
				t.Fatalf("read model err=%v", callErr)
			}
		case fuzzMetadataFence:
			if !errors.Is(callErr, ftlmetadatafences.ErrMetadataBlockExcluded) {
				t.Fatalf("fence model err=%v", callErr)
			}
		case fuzzDurableMetadataOwner:
			if !errors.Is(callErr, ftlterminalowner.ErrMetadataOwner) {
				t.Fatalf("durable-owner model err=%v", callErr)
			}
		case fuzzIncomplete:
			if callErr != ftlmetadataslotreader.ErrIncompleteErase {
				t.Fatalf("incomplete model err=%v", callErr)
			}
		case fuzzAbsent:
			if callErr != ErrPredecessorAbsent {
				t.Fatalf("absent model err=%v", callErr)
			}
		case fuzzAlreadyErased:
			if callErr != ErrLeadAlreadyErased {
				t.Fatalf("erased model err=%v", callErr)
			}
		case fuzzAdvancedSpent:
			if callErr != ErrPredecessorEraseAdvanced {
				t.Fatalf("spent model err=%v", callErr)
			}
		case fuzzGenerationMismatch:
			if callErr != ErrPredecessorGenerationMismatch {
				t.Fatalf("generation model err=%v", callErr)
			}
		case fuzzWearMismatch:
			if callErr != ErrPredecessorLeadWearMismatch {
				t.Fatalf("wear model err=%v", callErr)
			}
		case fuzzEraseLimit:
			if callErr != nandblockerasecuts.ErrEraseLimit {
				t.Fatalf("limit model err=%v", callErr)
			}
		case fuzzNotVersionTwo:
			if callErr != ErrSelectedAuthorityNotVersionTwo {
				t.Fatalf("version model err=%v", callErr)
			}
		case fuzzLiveMetadataOwner:
			var ownerErr ftlmetadatadevice.MetadataBlockHasOwners
			wantBlock := int64(0)
			if input.fixture.selected == ftlcheckpointlayout.BankB {
				wantBlock = 1
			}
			if !errors.As(callErr, &ownerErr) || ownerErr.Block != wantBlock {
				t.Fatalf("live-owner model block=%d err=%v", wantBlock, callErr)
			}
		}
		after, err := input.fixture.device.ObserveMedia()
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(before, after) {
			t.Fatal("qualification changed device media")
		}
	})
}

func makeAbsentFixture(t testing.TB, selected ftlcheckpointlayout.Bank) fixture {
	base := makeFixture(t, selected)
	media, err := base.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	lead := 0
	if selected == ftlcheckpointlayout.BankA {
		lead = 1
	}
	mapImage := base.device.Snapshot().Map
	for page := range media.Blocks[lead].Pages {
		media.Blocks[lead].Pages[page].Programmed = false
		for i := range media.Blocks[lead].Pages[page].Bytes {
			media.Blocks[lead].Pages[page].Bytes[i] = 0xff
		}
		mapImage.PhysicalStatus[lead*int(ppb)+page] = ftlpagemap.Free
	}
	base.device, err = ftlnandrelocation.RestoreQuiescent(media, mapImage)
	if err != nil {
		t.Fatal(err)
	}
	return base
}
func makeLiveMetadataOwnerFixture(t testing.TB, selected ftlcheckpointlayout.Bank) fixture {
	base := makeFixture(t, selected)
	media, err := base.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	mapImage := base.device.Snapshot().Map
	physical := int64(0)
	if selected == ftlcheckpointlayout.BankB {
		physical = 8
	}
	block := int(physical / ppb)
	page := int(physical % ppb)
	if !media.Blocks[block].Pages[page].Programmed {
		t.Fatalf("live owner fixture page %d not programmed", physical)
	}
	old := mapImage.LogicalToPhysical[0]
	if old >= 0 && old != physical {
		mapImage.PhysicalStatus[int(old)] = ftlpagemap.Stale
	}
	mapImage.LogicalToPhysical[0] = physical
	mapImage.PhysicalStatus[int(physical)] = ftlpagemap.Live
	base.device, err = ftlnandrelocation.RestoreQuiescent(media, mapImage)
	if err != nil {
		t.Fatal(err)
	}
	return base
}

func TestQualifyDetectsLiveReservedPageMapOwner(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	media, err := f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	mapImage := f.device.Snapshot().Map
	physical := int64(0) // programmed checkpoint page in reserved metadata block zero
	if !media.Blocks[0].Pages[0].Programmed {
		t.Fatal("fixture page zero is not programmed")
	}
	old := mapImage.LogicalToPhysical[0]
	if old >= 0 && old != physical {
		mapImage.PhysicalStatus[int(old)] = ftlpagemap.Stale
	}
	mapImage.LogicalToPhysical[0] = physical
	mapImage.PhysicalStatus[int(physical)] = ftlpagemap.Live
	restored, err := ftlnandrelocation.RestoreQuiescent(media, mapImage)
	if err != nil {
		t.Fatalf("restore live metadata owner: %v", err)
	}
	got, err := qualifyReadOnly(t, restored, f.metadata, f.ledger, f.profile, f.a, f.b)
	var ownerErr ftlmetadatadevice.MetadataBlockHasOwners
	if !errors.As(err, &ownerErr) || ownerErr.Block != 0 || got != (Result{}) {
		t.Fatalf("live owner result=%+v err=%v", got, err)
	}
}

func TestQualifyAbsentUnchangedAndErasedLeadAreDistinct(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	media, err := f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	// Model a durable image where the predecessor lead is blank but its
	// completed-wear counter did not advance: the authority must refuse it as
	// absent rather than infer that an erase occurred.
	mapImage := f.device.Snapshot().Map
	for page := range media.Blocks[1].Pages {
		media.Blocks[1].Pages[page].Programmed = false
		for i := range media.Blocks[1].Pages[page].Bytes {
			media.Blocks[1].Pages[page].Bytes[i] = 0xff
		}
		mapImage.PhysicalStatus[ppb+int64(page)] = ftlpagemap.Free
	}
	restored, err := ftlnandrelocation.RestoreQuiescent(media, mapImage)
	if err != nil {
		t.Fatalf("restore absent predecessor capture: %v", err)
	}
	got, err := qualifyReadOnly(t, restored, f.metadata, f.ledger, f.profile, f.a, f.b)
	if err != ErrPredecessorAbsent || got != (Result{}) {
		t.Fatalf("absent unchanged lead result=%+v err=%v", got, err)
	}
}

func TestQualifyVersionOneSelectionRefusesAfterMount(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	// Removing the selected successor's lead exposes the still-complete v1
	// bank. Mount succeeds with the legacy authority, after which this API
	// must refuse because it has no v2 predecessor evidence.
	f.device, _, _ = f.device.EraseBlock(0, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
	got, err := result(t, f)
	if err != ErrSelectedAuthorityNotVersionTwo || got != (Result{}) {
		t.Fatalf("v1 result=%+v err=%v", got, err)
	}
}

func TestQualifyPredecessorGenerationAndRecordedWear(t *testing.T) {
	wrongGeneration := makeFixtureConfigured(t, ftlcheckpointlayout.BankA, testRecord(), 1, 4, 3, 0, -1)
	got, err := result(t, wrongGeneration)
	if err != ErrPredecessorGenerationMismatch || got != (Result{}) {
		t.Fatalf("generation mismatch result=%+v err=%v", got, err)
	}

	for _, delta := range []int64{1, -1} {
		wrongWear := makeFixtureConfigured(t, ftlcheckpointlayout.BankA, testRecord(), 1, 2, 1, delta, -1)
		got, err = result(t, wrongWear)
		if err != ErrPredecessorLeadWearMismatch || got != (Result{}) {
			t.Fatalf("lead wear mismatch delta=%d result=%+v err=%v", delta, got, err)
		}
	}
}

func TestQualifyMatchingLeadAtEraseCeilingRefuses(t *testing.T) {
	f := makeFixtureConfigured(t, ftlcheckpointlayout.BankA, testRecord(), 1, 2, 1, 0, 10)
	got, err := result(t, f)
	if err != nandblockerasecuts.ErrEraseLimit || got != (Result{}) {
		t.Fatalf("erase ceiling result=%+v err=%v", got, err)
	}
}

func TestQualifyFindsVersionTwoPredecessorInOneTwoThreeHistory(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankB) // A1 then B2.
	// Remove generation one so its bank can receive generation three. This
	// completed erase leaves B2 intact as the immediate v2 predecessor.
	f.device, _, _ = f.device.EraseBlock(0, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
	media, err := f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	pred := ftlcheckpointbankpublicationplan.Predecessor{Generation: 2, LeadErases: media.Blocks[1].CompletedErases}
	f.device = publish(t, f.device, mustArea(t, f), ftlcheckpointlayout.BankA, 3, testRecord(), &pred)
	got, err := result(t, f)
	if err != nil {
		t.Fatal(err)
	}
	if got.SuccessorBank != ftlcheckpointlayout.BankA || got.SuccessorGeneration != 3 || got.DisplacedBank != ftlcheckpointlayout.BankB || got.DisplacedGeneration != 2 {
		t.Fatalf("one-two-three result=%+v", got)
	}
}

func mustArea(t testing.TB, f fixture) ftlcheckpointlayout.Layout {
	t.Helper()
	area, err := ftlcheckpointlayout.New(f.metadata, f.a, f.b)
	if err != nil {
		t.Fatal(err)
	}
	return area
}

func TestQualifyCommittedSuccessorAfterLostAcknowledgement(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankB) // A1, then B2.
	// Reuse A after clearing A1 to create A3, then publish B4 with a lost
	// acknowledgement after its authority bytes are durable.
	f.device, _, _ = f.device.EraseBlock(0, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
	media, err := f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	preA := ftlcheckpointbankpublicationplan.Predecessor{Generation: 2, LeadErases: media.Blocks[1].CompletedErases}
	f.device = publish(t, f.device, mustArea(t, f), ftlcheckpointlayout.BankA, 3, testRecord(), &preA)
	f.device, _, _ = f.device.EraseBlock(1, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
	media, err = f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	pred := ftlcheckpointbankpublicationplan.Predecessor{Generation: 3, LeadErases: media.Blocks[0].CompletedErases}
	f.device = publishWithCut(t, f.device, mustArea(t, f), ftlcheckpointlayout.BankB, 4, testRecord(), &pred, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	got, err := result(t, f)
	if err != nil {
		t.Fatal(err)
	}
	if got.SuccessorBank != ftlcheckpointlayout.BankB || got.SuccessorGeneration != 4 || got.DisplacedBank != ftlcheckpointlayout.BankA || got.DisplacedGeneration != 3 {
		t.Fatalf("lost-ack committed result=%+v", got)
	}
}

func TestQualifyPublicAdmissionBoundaryErrors(t *testing.T) {
	f := makeFixture(t, ftlcheckpointlayout.BankA)
	got, err := qualifyReadOnly(t, ftlnandrelocation.Device{}, f.metadata, f.ledger, f.profile, f.a, f.b)
	if !errors.Is(err, ftlpagemap.ErrInvalidGeometry) || got != (Result{}) {
		t.Fatalf("zero-device result=%+v err=%v", got, err)
	}

	brokenProfile, profileErr := nandinservicereadfaults.New(7, int(ppb))
	if profileErr != nil {
		t.Fatal(profileErr)
	}
	got, err = qualifyReadOnly(t, f.device, f.metadata, f.ledger, brokenProfile, f.a, f.b)
	if err != ftlmetadataslotreader.ErrGeometryMismatch || got != (Result{}) {
		t.Fatalf("profile geometry result=%+v err=%v", got, err)
	}

	got, err = qualifyReadOnly(t, f.device, f.metadata, f.ledger, f.profile, []int64{0}, f.b)
	if err != ftlcheckpointlayout.ErrMissingAssignment || got != (Result{}) {
		t.Fatalf("partition result=%+v err=%v", got, err)
	}
}

func TestQualifyAbsentCandidateRejectsWearBeyondOneErase(t *testing.T) {
	f := makeAbsentFixture(t, ftlcheckpointlayout.BankA)
	media, err := f.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	media.Blocks[1].CompletedErases += 2
	device, err := ftlnandrelocation.RestoreQuiescent(media, f.device.Snapshot().Map)
	if err != nil {
		t.Fatal(err)
	}
	f.device = device
	got, err := result(t, f)
	if err != ErrPredecessorLeadWearMismatch || got != (Result{}) {
		t.Fatalf("absent multi-erase result=%+v err=%v", got, err)
	}
}
