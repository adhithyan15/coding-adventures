package ftlcheckpointbankreplacement

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointbankcapturedmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-captured-mount"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatadevice "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	capturedBlocks      = int64(8)
	capturedPagesPerBlk = int64(8)
	capturedPhysical    = capturedBlocks * capturedPagesPerBlk
	capturedLogical     = int64(8)
)

type capturedFixture struct {
	device   ftlnandrelocation.Device
	metadata ftlmetadatalayout.Layout
	profile  nandinservicereadfaults.Profile
	media    ftlnandrelocation.MediaObservation
	bankA    []int64
	bankB    []int64
}

func makeCapturedFixture(t testing.TB, oldBank ftlcheckpointlayout.Bank, makeV2 bool) capturedFixture {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(capturedLogical, capturedPhysical, 53, capturedPagesPerBlk, 10)
	if err != nil {
		t.Fatal(err)
	}
	for block, count := range []int{3, 1, 5, 2, 4, 6, 7, 8} {
		for n := 0; n < count; n++ {
			programmed, _, programErr := device.ProgramUnownedPage(int64(block), 0, bytes.Repeat([]byte{0x11}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if programErr != nil {
				t.Fatalf("seed stale page block=%d iteration=%d err=%v", block, n, programErr)
			}
			device = programmed
			next, receipt, eraseErr := device.EraseBlock(int64(block), nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
			if eraseErr != nil || !receipt.Released || !receipt.Acknowledged {
				t.Fatalf("seed wear block=%d iteration=%d receipt=%#v err=%v", block, n, receipt, eraseErr)
			}
			device = next
		}
	}
	metadata, err := ftlmetadatalayout.New(capturedBlocks, capturedPagesPerBlk, []int64{0, 1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(int(capturedBlocks), int(capturedPagesPerBlk))
	if err != nil {
		t.Fatal(err)
	}
	bankA, bankB := []int64{0, 2}, []int64{1, 3}
	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	data, _, err := device.ProgramUnownedPage(4, 0, bytes.Repeat([]byte{0x37}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device = data
	record := capturedRecord()
	oldPlan, err := ftlcheckpointbankpublicationplan.Compose(area, oldBank, 1, record, 0)
	if err != nil {
		t.Fatal(err)
	}
	device = applyCheckpointPlan(t, device, oldPlan)
	if !makeV2 {
		return capturedFixture{device: device, metadata: metadata, profile: profile, media: observeCapturedMedia(t, device), bankA: bankA, bankB: bankB}
	}
	oldBlock := bankA[0]
	newBank := ftlcheckpointlayout.BankB
	if oldBank == ftlcheckpointlayout.BankB {
		oldBlock, newBank = bankB[0], ftlcheckpointlayout.BankA
	}
	next, eraseReceipt, err := device.EraseBlock(oldBlock, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || !eraseReceipt.Released || eraseReceipt.Acknowledged {
		t.Fatalf("lost acknowledgement erase receipt=%#v err=%v", eraseReceipt, err)
	}
	device = next
	mediaAfterErase := observeCapturedMedia(t, device)
	predecessorWear := mediaAfterErase.Blocks[int(oldBlock)].CompletedErases
	newPlan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(area, newBank, 2, record, 0,
		ftlcheckpointbankpublicationplan.Predecessor{Generation: 1, LeadErases: predecessorWear})
	if err != nil {
		t.Fatal(err)
	}
	device = applyCheckpointPlan(t, device, newPlan)
	return capturedFixture{device: device, metadata: metadata, profile: profile, media: observeCapturedMedia(t, device), bankA: bankA, bankB: bankB}
}

func capturedRecord() ftlcheckpointrecord.Record {
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 32, CompletedErases: 4}
	return ftlcheckpointrecord.Record{
		LogicalPages: capturedLogical, PhysicalPages: capturedPhysical,
		Last: ftlmetadatarecordslot.Observation{
			State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: mapping,
		},
		HasLast: true,
		Owners:  []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 32, PublicationSequence: 1, CompletedErases: 4}},
	}
}

func applyCheckpointPlan(t testing.TB, device ftlnandrelocation.Device, plan ftlcheckpointbankpublicationplan.Plan) ftlnandrelocation.Device {
	t.Helper()
	for _, write := range plan.Writes {
		next, receipt, err := device.ProgramUnownedPage(write.Slot.Block, write.Slot.Page, write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil || !receipt.Programmed || !receipt.Acknowledged {
			t.Fatalf("program slot=%#v receipt=%#v err=%v", write.Slot, receipt, err)
		}
		device = next
	}
	return device
}

func observeCapturedMedia(t testing.TB, device ftlnandrelocation.Device) ftlnandrelocation.MediaObservation {
	t.Helper()
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return media
}

func TestPrepareCapturedSuccessorUsesSelectedLeadingBlockWear(t *testing.T) {
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		for _, versioned := range []bool{false, true} {
			name := "v1"
			if versioned {
				name = "v2-lost-ack"
			}
			t.Run(name+"-old-bank-"+string(rune('A'+oldBank)), func(t *testing.T) {
				fixture := makeCapturedFixture(t, oldBank, versioned)
				before := fixture.media
				mounted, err := ftlcheckpointbankcapturedmount.Mount(before, fixture.metadata, fixture.profile, fixture.bankA, fixture.bankB)
				if err != nil {
					t.Fatalf("capture mount: %v", err)
				}
				got, err := PrepareCapturedSuccessor(before, fixture.metadata, fixture.profile, fixture.bankA, fixture.bankB)
				if err != nil {
					t.Fatalf("PrepareCapturedSuccessor: %v", err)
				}
				selected := ftlcheckpointlayout.Bank(mounted.Mounted.Authority.Bank)
				leading := fixture.bankA[0]
				if selected == ftlcheckpointlayout.BankB {
					leading = fixture.bankB[0]
				}
				wantTarget := ftlcheckpointlayout.BankA
				if selected == ftlcheckpointlayout.BankA {
					wantTarget = ftlcheckpointlayout.BankB
				}
				if got.Target != wantTarget || got.Generation != mounted.Mounted.Authority.Generation+1 ||
					got.PredecessorGeneration != mounted.Mounted.Authority.Generation ||
					got.PredecessorLeadErases != before.Blocks[int(leading)].CompletedErases {
					t.Fatalf("successor=%#v selected=%#v leading=%d wear=%d", got, mounted.Mounted.Authority, leading, before.Blocks[int(leading)].CompletedErases)
				}
				later := fixture.bankA[1]
				alternate := fixture.bankB[0]
				if selected == ftlcheckpointlayout.BankB {
					later, alternate = fixture.bankB[1], fixture.bankA[0]
				}
				if got.PredecessorLeadErases == before.Blocks[int(later)].CompletedErases || got.PredecessorLeadErases == before.Blocks[int(alternate)].CompletedErases {
					t.Fatalf("fixture did not distinguish leading/later/alternate wear: leading=%d later=%d alternate=%d", got.PredecessorLeadErases, before.Blocks[int(later)].CompletedErases, before.Blocks[int(alternate)].CompletedErases)
				}
				if !reflect.DeepEqual(before, observeCapturedMedia(t, fixture.device)) {
					t.Fatal("preparation changed captured media")
				}
				fixture.bankA[0] = 7
				reservation, reserveErr := got.Area.Reserve(ftlcheckpointlayout.BankA, 16, 0)
				if reserveErr != nil || reservation.Fragments[0].Block != 0 {
					t.Fatalf("successor area aliases input partition: %#v %v", reservation, reserveErr)
				}
				if len(got.Snapshot.Owners) != 1 || got.Snapshot.Owners[0].Physical != 32 {
					t.Fatalf("snapshot owner=%#v", got.Snapshot.Owners)
				}
				got.Snapshot.Owners[0].Physical = 33
				repeated, repeatErr := PrepareCapturedSuccessor(before, fixture.metadata, fixture.profile, []int64{0, 2}, []int64{1, 3})
				if repeatErr != nil || repeated.Snapshot.Owners[0].Physical != 32 {
					t.Fatalf("successor snapshot is not detached: %#v err=%v", repeated.Snapshot, repeatErr)
				}
			})
		}
	}
}

func TestPrepareCapturedSuccessorRefusesUnsettledEraseAndUnreadableOwner(t *testing.T) {
	partial := makeCapturedFixture(t, ftlcheckpointlayout.BankA, false)
	partial.device, _, _ = partial.device.EraseBlock(0, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	partial.media = observeCapturedMedia(t, partial.device)
	if got, err := PrepareCapturedSuccessor(partial.media, partial.metadata, partial.profile, partial.bankA, partial.bankB); err != ftlmetadataslotreader.ErrIncompleteErase || !reflect.DeepEqual(got, Successor{}) {
		t.Fatalf("selected-bank partial erase result=%#v err=%v", got, err)
	}
	unrelated := makeCapturedFixture(t, ftlcheckpointlayout.BankA, false)
	unrelated.device, _, _ = unrelated.device.ProgramUnownedPage(6, 0, bytes.Repeat([]byte{0x61}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	unrelated.device, _, _ = unrelated.device.EraseBlock(6, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
	unrelated.media = observeCapturedMedia(t, unrelated.device)
	if got, err := PrepareCapturedSuccessor(unrelated.media, unrelated.metadata, unrelated.profile, unrelated.bankA, unrelated.bankB); err != ftlmetadatadevice.ErrCheckpointUnsettledErase || !reflect.DeepEqual(got, Successor{}) {
		t.Fatalf("unrelated partial erase result=%#v err=%v", got, err)
	}

	readable := makeCapturedFixture(t, ftlcheckpointlayout.BankA, false)
	profile, err := readable.profile.MarkUnavailable(4)
	if err != nil {
		t.Fatal(err)
	}
	got, err := PrepareCapturedSuccessor(readable.media, readable.metadata, profile, readable.bankA, readable.bankB)
	var unreadable ftlmetadatadevice.UnsettledOwnerError
	if !errors.As(err, &unreadable) || unreadable.Logical != 0 || !reflect.DeepEqual(got, Successor{}) {
		t.Fatalf("unreadable owner result=%#v err=%T %v", got, err, err)
	}
}

func TestCleanCapturedSuccessorUsesMountedBankForLeadingWearControl(t *testing.T) {
	for _, selectedBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		fixture := makeCapturedFixture(t, selectedBank, false)
		mounted, err := ftlcheckpointbankcapturedmount.Mount(fixture.media, fixture.metadata, fixture.profile, fixture.bankA, fixture.bankB)
		if err != nil {
			t.Fatal(err)
		}
		result, err := PrepareCapturedSuccessor(fixture.media, fixture.metadata, fixture.profile, fixture.bankA, fixture.bankB)
		if err != nil {
			t.Fatal(err)
		}
		leading := fixture.bankA[0]
		wantTarget := ftlcheckpointlayout.BankB
		if selectedBank == ftlcheckpointlayout.BankB {
			leading, wantTarget = fixture.bankB[0], ftlcheckpointlayout.BankA
		}
		wantWear := fixture.media.Blocks[int(leading)].CompletedErases
		if result.Target != wantTarget || result.PredecessorGeneration != mounted.Mounted.Authority.Generation || result.PredecessorLeadErases != wantWear {
			t.Fatalf("captured leading bank/wear binding: result=%#v authority=%#v leading=%d wear=%d", result, mounted.Mounted.Authority, leading, wantWear)
		}
	}
}

func TestCleanCapturedSuccessorUsesObservedWearControl(t *testing.T) {
	fixture := makeCapturedFixture(t, ftlcheckpointlayout.BankA, false)
	result, err := PrepareCapturedSuccessor(fixture.media, fixture.metadata, fixture.profile, fixture.bankA, fixture.bankB)
	if err != nil {
		t.Fatal(err)
	}
	if result.PredecessorLeadErases != fixture.media.Blocks[int(fixture.bankA[0])].CompletedErases || result.PredecessorLeadErases == 0 {
		t.Fatalf("must use nonzero captured leading-block wear: result=%#v captured=%d", result, fixture.media.Blocks[int(fixture.bankA[0])].CompletedErases)
	}
}

func cloneCapturedMedia(input ftlnandrelocation.MediaObservation) ftlnandrelocation.MediaObservation {
	output := input
	output.Blocks = append([]nandblockerasecuts.Block(nil), input.Blocks...)
	for block := range output.Blocks {
		output.Blocks[block].Pages = append([]nandblockerasecuts.Page(nil), input.Blocks[block].Pages...)
		for page := range output.Blocks[block].Pages {
			output.Blocks[block].Pages[page].Bytes = append([]byte(nil), input.Blocks[block].Pages[page].Bytes...)
		}
	}
	return output
}

func FuzzPrepareCapturedSuccessor(f *testing.F) {
	f.Add(byte(0), false)
	f.Add(byte(3), true)
	f.Add(byte(255), false)
	fixture := makeCapturedFixture(f, ftlcheckpointlayout.BankA, false)
	f.Fuzz(func(t *testing.T, blockByte byte, unavailable bool) {
		media := cloneCapturedMedia(fixture.media)
		profile := fixture.profile
		if unavailable {
			var err error
			profile, err = profile.MarkUnavailable(4)
			if err != nil {
				t.Fatal(err)
			}
		}
		if blockByte%8 == 7 {
			media.Blocks[4].CompletedErases = ^uint64(0)
		}
		before := cloneCapturedMedia(media)
		result, err := PrepareCapturedSuccessor(media, fixture.metadata, profile, []int64{0, 2}, []int64{1, 3})
		if err != nil {
			if !reflect.DeepEqual(result, Successor{}) {
				t.Fatalf("refusal returned partial result %#v: %v", result, err)
			}
		} else if result.Target != ftlcheckpointlayout.BankB || result.Generation != 2 || result.PredecessorGeneration != 1 || result.PredecessorLeadErases != 3 {
			t.Fatalf("unexpected captured successor %#v", result)
		}
		if !reflect.DeepEqual(media, before) {
			t.Fatal("captured successor preparation mutated its media observation")
		}
	})
}
