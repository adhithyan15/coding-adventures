package ftlcheckpointcapturedmount

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	testBlocks      = int64(4)
	testPagesPerBlk = int64(8)
	testPhysical    = testBlocks * testPagesPerBlk
	testLogical     = int64(8)
)

func newDevice(t testing.TB) ftlnandrelocation.Device {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(testLogical, testPhysical, 53, testPagesPerBlk, 3)
	if err != nil {
		t.Fatal(err)
	}
	return device
}

func newMetadata(t testing.TB) ftlmetadatalayout.Layout {
	t.Helper()
	layout, err := ftlmetadatalayout.New(testBlocks, testPagesPerBlk, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	return layout
}

func newProfile(t testing.TB) nandinservicereadfaults.Profile {
	t.Helper()
	profile, err := nandinservicereadfaults.New(int(testBlocks), int(testPagesPerBlk))
	if err != nil {
		t.Fatal(err)
	}
	return profile
}

func checkpointRecord(logical, physical int64) ftlcheckpointrecord.Record {
	return ftlcheckpointrecord.Record{LogicalPages: logical, PhysicalPages: physical}
}

func checkpointWithOneOwner() ftlcheckpointrecord.Record {
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 16}
	return ftlcheckpointrecord.Record{
		LogicalPages: testLogical, PhysicalPages: testPhysical,
		Last:    ftlmetadatarecordslot.Observation{Family: ftlmetadatarecordslot.Mapping, State: ftlmappingrecordpage.Committed, Mapping: mapping},
		HasLast: true,
		Owners:  []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 16, PublicationSequence: 1}},
	}
}

func programPlan(t testing.TB, device ftlnandrelocation.Device, plan ftlcheckpointbankpublicationplan.Plan) ftlnandrelocation.Device {
	t.Helper()
	for _, write := range plan.Writes {
		next, receipt, err := device.ProgramUnownedPage(write.Slot.Block, write.Slot.Page, write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil || !receipt.Programmed || !receipt.Acknowledged {
			t.Fatalf("program slot %#v receipt=%#v err=%v", write.Slot, receipt, err)
		}
		device = next
	}
	return device
}

func bankBlocks(oldBank ftlcheckpointlayout.Bank) (a, b []int64) {
	if oldBank == ftlcheckpointlayout.BankA {
		return []int64{0}, []int64{1}
	}
	return []int64{1}, []int64{0}
}

func oldBankImageOn(t testing.TB, record ftlcheckpointrecord.Record, bank ftlcheckpointlayout.Bank) ftlnandrelocation.Device {
	t.Helper()
	device := newDevice(t)
	metadata := newMetadata(t)
	bankA, bankB := bankBlocks(bank)
	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ftlcheckpointbankpublicationplan.Compose(area, bank, 1, record, 0)
	if err != nil {
		t.Fatal(err)
	}
	return programPlan(t, device, plan)
}

func oldBankImage(t testing.TB, record ftlcheckpointrecord.Record) ftlnandrelocation.Device {
	return oldBankImageOn(t, record, ftlcheckpointlayout.BankA)
}

func successorImage(t testing.TB, oldBank ftlcheckpointlayout.Bank, eraseCut nandblockerasecuts.Cut, leadingErases uint64, record ftlcheckpointrecord.Record) (ftlnandrelocation.Device, ftlcheckpointlayout.Layout) {
	t.Helper()
	bankA, bankB := bankBlocks(oldBank)
	newBank := ftlcheckpointlayout.BankA
	if oldBank == ftlcheckpointlayout.BankA {
		newBank = ftlcheckpointlayout.BankB
	}
	device := oldBankImageOn(t, checkpointRecord(testLogical, testPhysical), oldBank)
	oldBlocks := bankA
	if oldBank == ftlcheckpointlayout.BankB {
		oldBlocks = bankB
	}
	device, receipt, err := device.EraseBlock(oldBlocks[0], eraseCut)
	if err != nil {
		t.Fatal(err)
	}
	if eraseCut.Kind == nandblockerasecuts.Complete {
		if !receipt.Released || !receipt.Acknowledged {
			t.Fatalf("complete erase receipt=%#v", receipt)
		}
	} else if eraseCut.Kind == nandblockerasecuts.AfterMedia {
		if !receipt.Released || receipt.Acknowledged {
			t.Fatalf("lost-ack erase receipt=%#v", receipt)
		}
	} else if receipt.Released || receipt.Acknowledged {
		t.Fatalf("partial erase receipt=%#v", receipt)
	}
	metadata := newMetadata(t)
	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(area, newBank, 2, record, 0,
		ftlcheckpointbankpublicationplan.Predecessor{Generation: 1, LeadErases: leadingErases})
	if err != nil {
		t.Fatal(err)
	}
	device = programPlan(t, device, plan)
	return device, area
}

func capture(t testing.TB, device ftlnandrelocation.Device) ftlnandrelocation.MediaObservation {
	t.Helper()
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return media
}

func TestMountCapturedActualPrefixEraseAndLostAcknowledgement(t *testing.T) {
	for _, tc := range []struct {
		name          string
		cut           nandblockerasecuts.Cut
		leadingErases uint64
	}{
		{"zero-page-prefix", nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0}, 0},
		{"later-page-prefix", nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 2}, 0},
		{"full-media-lost-ack", nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterMedia}, 1},
	} {
		for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			bankA, bankB := bankBlocks(oldBank)
			newBank := ftlcheckpointlayout.BankA
			if oldBank == ftlcheckpointlayout.BankA {
				newBank = ftlcheckpointlayout.BankB
			}
			t.Run(fmt.Sprintf("%s-old-%d", tc.name, oldBank), func(t *testing.T) {
				device, _ := successorImage(t, oldBank, tc.cut, tc.leadingErases, checkpointRecord(testLogical, testPhysical))
				before := capture(t, device)
				profile := newProfile(t)
				got, err := Mount(before, newMetadata(t), profile, bankA, bankB)
				if err != nil {
					t.Fatalf("Mount: %v", err)
				}
				if got.Mounted.Authority.Bank != uint8(newBank) || got.Mounted.Authority.Generation != 2 || got.Mounted.PredecessorGeneration != 1 || got.Mounted.PredecessorLeadErases != tc.leadingErases {
					t.Fatalf("mounted successor=%#v", got.Mounted)
				}
				if got.Mounted.LogicalPages != before.LogicalPages || got.Mounted.PhysicalPages != int64(len(before.Blocks))*before.PagesPerBlock {
					t.Fatalf("mounted dimensions %d/%d for capture %d/%d", got.Mounted.LogicalPages, got.Mounted.PhysicalPages, before.LogicalPages, int64(len(before.Blocks))*before.PagesPerBlock)
				}
				if !reflect.DeepEqual(before, capture(t, device)) {
					t.Fatal("mount changed physical image")
				}
				firstReservation, err := got.Area.Reserve(ftlcheckpointlayout.BankA, 52, 0)
				if err != nil {
					t.Fatal(err)
				}
				firstReservation.Fragments[0].Block = 3
				secondReservation, err := got.Area.Reserve(ftlcheckpointlayout.BankA, 52, 0)
				if err != nil || secondReservation.Fragments[0].Block != bankA[0] {
					t.Fatalf("result area was not independently owned: slot=%#v err=%v", secondReservation.Fragments[0], err)
				}
				if len(got.Mounted.Owners) > 0 {
					got.Mounted.Owners[0].Logical = -999
					if !reflect.DeepEqual(before, capture(t, device)) {
						t.Fatal("result owner mutation changed source media")
					}
				}
			})
		}
	}
}

func TestMountCapturedSkipsObsoleteIncompletePredecessorSuffix(t *testing.T) {
	device, _ := successorImage(t, ftlcheckpointlayout.BankA, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0}, 0, checkpointRecord(testLogical, testPhysical))
	media := capture(t, device)
	// Corrupt only the final old-bank page. Selection must use the successor's
	// verified predecessor evidence and mount only the new bank's suffix.
	media.Blocks[0].Pages[7].Bytes = media.Blocks[0].Pages[7].Bytes[:52]
	got, err := Mount(media, newMetadata(t), newProfile(t), []int64{0}, []int64{1})
	if err != nil || got.Mounted.Authority.Generation != 2 {
		t.Fatalf("obsolete predecessor suffix was read: generation=%d err=%v", got.Mounted.Authority.Generation, err)
	}
}

func TestMountCapturedLeavesUnrelatedIncompleteBlockAlone(t *testing.T) {
	device := oldBankImage(t, checkpointRecord(testLogical, testPhysical))
	device, _, err := device.ProgramUnownedPage(2, 0, bytes.Repeat([]byte{0x5a}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, receipt, err := device.EraseBlock(2, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
	media, observeErr := device.ObserveMedia()
	if err != nil || observeErr != nil || receipt.Released || !media.Blocks[2].IncompleteErase {
		t.Fatalf("unrelated partial erase receipt=%#v err=%v", receipt, err)
	}
	got, err := Mount(capture(t, device), newMetadata(t), newProfile(t), []int64{0}, []int64{1})
	if err != nil || got.Mounted.Authority.Generation != 1 {
		t.Fatalf("unrelated incomplete block affected mount: generation=%d err=%v", got.Mounted.Authority.Generation, err)
	}
}

func TestMountCapturedPreservesProtectedReadAndSuffixErrors(t *testing.T) {
	device := oldBankImage(t, checkpointRecord(testLogical, testPhysical))
	media := capture(t, device)
	profile := newProfile(t)
	profile, err := profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	if got, mountErr := Mount(media, newMetadata(t), profile, []int64{0}, []int64{1}); !reflect.DeepEqual(got, Result{}) || mountErr != nandinservicereadfaults.ErrBlockUnavailable {
		t.Fatalf("protected read fault result=%#v err=%v", got, mountErr)
	}

	// A malformed later suffix page is reached only after both bank
	// authorities and all frame fragments are admitted.
	media = capture(t, device)
	plan, err := ftlcheckpointbankpublicationplan.Compose(mustArea(t), ftlcheckpointlayout.BankA, 1, checkpointRecord(testLogical, testPhysical), 0)
	if err != nil {
		t.Fatal(err)
	}
	suffixPage := len(plan.Writes)
	media.Blocks[0].Pages[suffixPage].Bytes = media.Blocks[0].Pages[suffixPage].Bytes[:52]
	if got, mountErr := Mount(media, newMetadata(t), newProfile(t), []int64{0}, []int64{1}); !reflect.DeepEqual(got, Result{}) || mountErr != nandpageprogramcuts.ErrInvalidPageState {
		t.Fatalf("selected suffix page-width refusal result=%#v err=%v", got, mountErr)
	}
}

func mustArea(t testing.TB) ftlcheckpointlayout.Layout {
	t.Helper()
	area, err := ftlcheckpointlayout.New(newMetadata(t), []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	return area
}

func TestMountCapturedDetachesDecodedOwnersAndPartition(t *testing.T) {
	device := newDevice(t)
	reserved := make([]bool, int(testPhysical))
	for page := int64(0); page < 2*testPagesPerBlk; page++ {
		reserved[int(page)] = true
	}
	device, receipt, err := device.WriteExcluding(0, bytes.Repeat([]byte{0x12}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}, reserved)
	if err != nil || !receipt.Published || receipt.Physical != 16 {
		t.Fatalf("data owner setup receipt=%#v err=%v", receipt, err)
	}
	plan, err := ftlcheckpointbankpublicationplan.Compose(mustArea(t), ftlcheckpointlayout.BankA, 1, checkpointWithOneOwner(), 0)
	if err != nil {
		t.Fatal(err)
	}
	device = programPlan(t, device, plan)
	media := capture(t, device)
	first, err := Mount(media, newMetadata(t), newProfile(t), []int64{0}, []int64{1})
	if err != nil || len(first.Mounted.Owners) != 1 || first.Mounted.Owners[0].Physical != 16 {
		t.Fatalf("mount owner=%#v err=%v", first.Mounted.Owners, err)
	}
	first.Mounted.Owners[0].Physical = 17
	bankA := []int64{0}
	second, err := Mount(media, newMetadata(t), newProfile(t), bankA, []int64{1})
	if err != nil || len(second.Mounted.Owners) != 1 || second.Mounted.Owners[0].Physical != 16 {
		t.Fatalf("mount result aliased prior result or input: owners=%#v err=%v", second.Mounted.Owners, err)
	}
	bankA[0] = 3
	reservation, err := second.Area.Reserve(ftlcheckpointlayout.BankA, 52, 0)
	if err != nil || reservation.Fragments[0].Block != 0 {
		t.Fatalf("result partition aliases caller list: first=%#v err=%v", reservation.Fragments[0], err)
	}
}

func TestMountCapturedValidationPrecedenceAndExactPartition(t *testing.T) {
	device := oldBankImage(t, checkpointRecord(testLogical, testPhysical))
	valid := capture(t, device)
	metadata := newMetadata(t)
	profile := newProfile(t)
	var zero ftlmetadatalayout.Layout
	if got, err := Mount(valid, zero, profile, nil, nil); !reflect.DeepEqual(got, Result{}) || err != ftlmetadatalayout.ErrUnconfigured {
		t.Fatalf("metadata fence precedence result=%#v err=%v", got, err)
	}
	wrongCapture := valid
	wrongCapture.Blocks = wrongCapture.Blocks[:3]
	wrongCapture.PageBytes = 1
	if got, err := Mount(wrongCapture, metadata, profile, nil, nil); !reflect.DeepEqual(got, Result{}) || err != ErrGeometryMismatch {
		t.Fatalf("capture shape precedence result=%#v err=%v", got, err)
	}
	wrongWidth := valid
	wrongWidth.PageBytes = 52
	if got, err := Mount(wrongWidth, metadata, nandinservicereadfaults.Profile{}, nil, nil); !reflect.DeepEqual(got, Result{}) || err != ErrPageWidth {
		t.Fatalf("page width precedence result=%#v err=%v", got, err)
	}
	if got, err := Mount(valid, metadata, nandinservicereadfaults.Profile{}, nil, nil); !reflect.DeepEqual(got, Result{}) || err != nandinservicereadfaults.ErrUnconfigured {
		t.Fatalf("unconfigured profile result=%#v err=%v", got, err)
	}
	badProfile, err := nandinservicereadfaults.New(3, int(testPagesPerBlk))
	if err != nil {
		t.Fatal(err)
	}
	if got, err := Mount(valid, metadata, badProfile, nil, nil); !reflect.DeepEqual(got, Result{}) || err != ftlmetadataslotreader.ErrGeometryMismatch {
		t.Fatalf("profile geometry result=%#v err=%v", got, err)
	}
	if got, err := Mount(valid, metadata, profile, []int64{0}, nil); !reflect.DeepEqual(got, Result{}) || err != ftlcheckpointlayout.ErrEmptyBank {
		t.Fatalf("partition admission result=%#v err=%v", got, err)
	}
}

func TestMountCapturedRejectsCheckpointDimensionsDifferentFromCapture(t *testing.T) {
	device := oldBankImage(t, checkpointRecord(testLogical, testPhysical-1))
	got, err := Mount(capture(t, device), newMetadata(t), newProfile(t), []int64{0}, []int64{1})
	if !reflect.DeepEqual(got, Result{}) || err != ErrMountedGeometryMismatch {
		t.Fatalf("mounted dimension mismatch result=%#v err=%v", got, err)
	}
}

func TestCleanCapturedMountReadsProtectedBytesOnlyControl(t *testing.T) {
	device := oldBankImage(t, checkpointRecord(testLogical, testPhysical))
	profile, err := newProfile(t).MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Mount(capture(t, device), newMetadata(t), profile, []int64{0}, []int64{1})
	if !reflect.DeepEqual(got, Result{}) || err != nandinservicereadfaults.ErrBlockUnavailable {
		t.Fatalf("unprotected metadata bytes were read: result=%#v err=%v", got, err)
	}
}

func TestCleanCapturedMountChecksPhysicalCountControl(t *testing.T) {
	device := oldBankImage(t, checkpointRecord(testLogical, testPhysical-1))
	media := capture(t, device)
	got, err := Mount(media, newMetadata(t), newProfile(t), []int64{0}, []int64{1})
	if !reflect.DeepEqual(got, Result{}) || err != ErrMountedGeometryMismatch {
		t.Fatalf("captured physical page count was ignored: result=%#v err=%v", got, err)
	}
}

func FuzzMountCapturedCheckpoint(f *testing.F) {
	f.Add(byte(0), byte(0), false)
	f.Add(byte(1), byte(3), true)
	f.Fuzz(func(t *testing.T, cutByte, bankByte byte, unavailable bool) {
		cut := nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int(cutByte % 7)}
		if cutByte%8 == 7 {
			cut = nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterMedia}
		}
		oldBank := ftlcheckpointlayout.Bank(bankByte % 2)
		bankA, bankB := bankBlocks(oldBank)
		device, _ := successorImage(t, oldBank, cut, func() uint64 {
			if cut.Kind == nandblockerasecuts.AfterMedia {
				return 1
			}
			return 0
		}(), checkpointRecord(testLogical, testPhysical))
		media := capture(t, device)
		profile := newProfile(t)
		if unavailable {
			profile, _ = profile.MarkUnavailable(int(bankByte % 2))
		}
		result, err := Mount(media, newMetadata(t), profile, bankA, bankB)
		if err == nil && (result.Mounted.LogicalPages != media.LogicalPages || result.Mounted.PhysicalPages != int64(len(media.Blocks))*media.PagesPerBlock) {
			t.Fatalf("mounted dimensions diverged: %#v", result.Mounted)
		}
		if err != nil && !reflect.DeepEqual(result, Result{}) {
			t.Fatalf("refusal returned partial result: %#v err=%v", result, err)
		}
	})
}

func TestMountCapturedHardReadErrorIsNotWrapped(t *testing.T) {
	device := oldBankImage(t, checkpointRecord(testLogical, testPhysical))
	profile, err := newProfile(t).MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	result, err := Mount(capture(t, device), newMetadata(t), profile, []int64{0}, []int64{1})
	if !reflect.DeepEqual(result, Result{}) || !errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) {
		t.Fatalf("hard read identity result=%#v err=%v", result, err)
	}
}
