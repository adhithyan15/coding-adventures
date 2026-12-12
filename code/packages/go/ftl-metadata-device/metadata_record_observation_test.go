package ftlmetadatadevice

import (
	"errors"
	"math"
	"math/rand"
	"reflect"
	"testing"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestObserveMetadataRecordBothFamiliesAcrossAllCuts(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 11, Logical: 7, Physical: 0, CompletedErases: 5}
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 19, Block: 1, CompletedErases: 23, Stale: []bool{true, false}}
	cuts := observationCuts()
	for _, family := range []ftlmetadatarecordslot.Family{ftlmetadatarecordslot.Mapping, ftlmetadatarecordslot.EraseIntent} {
		for index, cut := range cuts {
			t.Run(observationFamilyName(family)+"/"+itoa(index), func(t *testing.T) {
				device := newMetadataDevice(t, 1, 4, 2)
				var writeErr error
				if family == ftlmetadatarecordslot.Mapping {
					device, _, writeErr = ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, mapping, ftlnandrelocation.Cut(cut))
				} else {
					device, _, writeErr = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut(cut))
				}
				if writeErr != nil {
					t.Fatal(writeErr)
				}
				beforeRead := device.Snapshot()
				got, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
				if err != nil {
					t.Fatal(err)
				}
				wantState, wantFamily := observationForCut(cut, family)
				if got.Block != 1 || got.Page != 0 || got.CompletedErases != 0 || got.Slot.State != wantState || got.Slot.Family != wantFamily {
					t.Fatalf("physical+slot observation=%+v, want physical (1,0,0), state %v family %v", got, wantState, wantFamily)
				}
				if wantFamily == ftlmetadatarecordslot.Mapping && got.Slot.Mapping != mapping {
					t.Fatalf("mapping=%+v want %+v", got.Slot.Mapping, mapping)
				}
				if wantFamily == ftlmetadatarecordslot.EraseIntent && (got.Slot.EraseIntent.Sequence != intent.Sequence || got.Slot.EraseIntent.Block != intent.Block || got.Slot.EraseIntent.CompletedErases != intent.CompletedErases || !boolsEqual(got.Slot.EraseIntent.Stale, intent.Stale)) {
					t.Fatalf("intent=%+v want %+v", got.Slot.EraseIntent, intent)
				}
				if family == ftlmetadatarecordslot.Mapping {
					legacy, legacyErr := ObserveMetadataSlot(device, layout, ledger, profile, 1, 0)
					if legacyErr != nil || legacy.Block != got.Block || legacy.Page != got.Page || legacy.CompletedErases != got.CompletedErases || legacy.State != got.Slot.State || legacy.Record != got.Slot.Mapping {
						t.Fatalf("mixed mapping read differs from prior reader: mixed=%+v old=%+v/%v", got, legacy, legacyErr)
					}
				}
				if !sameSnapshot(device.Snapshot(), beforeRead) {
					t.Fatal("record observation mutated the device")
				}
			})
		}
	}
}

func TestObserveMetadataRecordKeepsTargetGenerationSeparateAndDetachesMask(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	first := ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 1, CompletedErases: 0, Stale: []bool{true, false}}
	device, _, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, first, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 2, Block: 1, CompletedErases: 23, Stale: []bool{true, true}}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	old, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
	if err != nil {
		t.Fatal(err)
	}
	if old.CompletedErases != 1 || old.Slot.EraseIntent.CompletedErases != 23 || old.Slot.EraseIntent.Stale[0] != true {
		t.Fatalf("physical generation and target identity collapsed: %+v", old)
	}
	old.Slot.EraseIntent.Stale[0] = false
	current, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
	if err != nil || current.Slot.EraseIntent.Stale[0] != true {
		t.Fatalf("read mask aliases device or another observation: %+v/%v", current, err)
	}
	if !sameSnapshot(device.Snapshot(), before) {
		t.Fatal("detached observation changed the retained device")
	}
	unrelated, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 1)
	if err != nil || unrelated.Slot.State != ftlmappingrecordpage.Erased || unrelated.Slot.Family != ftlmetadatarecordslot.NoRecord {
		t.Fatalf("unrelated metadata slot changed: %+v/%v", unrelated, err)
	}
}

func TestObserveMetadataRecordQualificationPrecedesReadAndDecode(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	bad := erasedMetadataPayload()
	copy(bad[:4], "JUNK")
	bad[len(bad)-1] = 0
	device, _, err := device.ProgramUnownedPage(1, 0, bad, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	unavailable, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	var unconfigured ftlmetadatalayout.Layout
	cases := []struct {
		name        string
		layout      ftlmetadatalayout.Layout
		profile     nandinservicereadfaults.Profile
		block, page int64
		want        error
	}{
		{"layout before physical decode", unconfigured, profile, 1, 0, ftlmetadatalayout.ErrUnconfigured},
		{"signed block before decode", layout, profile, math.MinInt64, 0, nandinservicereadfaults.ErrBlock},
		{"unavailable read before frame decode", layout, unavailable, 1, 0, nandinservicereadfaults.ErrBlockUnavailable},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			before := device.Snapshot()
			got, gotErr := ObserveMetadataRecord(device, tc.layout, ledger, tc.profile, tc.block, tc.page)
			if !errors.Is(gotErr, tc.want) || !reflect.DeepEqual(got, ftlmetadatarecordreader.Observation{}) || !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("qualification must precede mixed record read: got=%+v/%v want %v", got, gotErr, tc.want)
			}
		})
	}
	got, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
	if !errors.Is(err, ftlmetadatarecordslot.ErrUnknownFamily) || !reflect.DeepEqual(got, ftlmetadatarecordreader.Observation{}) {
		t.Fatalf("valid physical read must expose exact mixed-frame error: %+v/%v", got, err)
	}
	incomplete, _, err := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	got, err = ObserveMetadataRecord(incomplete, layout, ledger, profile, 1, 0)
	if !errors.Is(err, ftlmetadataslotreader.ErrIncompleteErase) || !reflect.DeepEqual(got, ftlmetadatarecordreader.Observation{}) {
		t.Fatalf("incomplete physical media must precede frame decode: %+v/%v", got, err)
	}
}

func TestObserveMetadataRecordChecksOwnersInOtherReservedBlocks(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1, 2})
	device := newMetadataDevice(t, 3, 6, 2)
	for logical := int64(0); logical < 3; logical++ {
		var err error
		device, _, err = device.Write(logical, erasedMetadataPayload(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	unavailable, err := profile.MarkUnavailable(2)
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	got, gotErr := ObserveMetadataRecord(device, layout, ledger, unavailable, 2, 0)
	var owner MetadataBlockHasOwners
	if !errors.As(gotErr, &owner) || owner.Block != 1 || !reflect.DeepEqual(got, ftlmetadatarecordreader.Observation{}) || !sameSnapshot(device.Snapshot(), before) {
		t.Fatalf("different reserved-block owner must precede read: observation=%+v owner=%+v err=%v", got, owner, gotErr)
	}
}

func TestSeededObserveMetadataRecordHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0x05e3b3c3))
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	for step := 0; step < 1024; step++ {
		device := newMetadataDevice(t, 1, 4, 2)
		family := ftlmetadatarecordslot.Family(1 + rng.Intn(2))
		cut := observationCuts()[rng.Intn(56)]
		if family == ftlmetadatarecordslot.Mapping {
			record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: uint64(step + 1), Logical: int64(step % 10), Physical: int64(step % 4), CompletedErases: 0}
			var err error
			device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut(cut))
			if err != nil {
				t.Fatalf("step %d mapping program: %v", step, err)
			}
		} else {
			intent := ftleraseroleevidence.RetainedIntent{Sequence: uint64(step + 1), Block: 1, CompletedErases: uint64(step % 24), Stale: []bool{true, rng.Intn(2) != 0}}
			var err error
			device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut(cut))
			if err != nil {
				t.Fatalf("step %d erase-intent program: %v", step, err)
			}
		}
		got, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
		if err != nil {
			t.Fatalf("step %d: %v", step, err)
		}
		wantState, _ := observationForCut(cut, family)
		if got.Slot.State != wantState || got.CompletedErases != 0 {
			t.Fatalf("step %d cut=%+v observation=%+v", step, cut, got)
		}
	}
}

func FuzzObserveMetadataRecord(f *testing.F) {
	for _, seed := range [][]byte{{0}, {1}, {0, 51}, {1, 52}, {0, 54}, {1, 55}, {255, 55}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 128 {
			t.Skip()
		}
		layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
		device := newMetadataDevice(t, 1, 4, 2)
		family := ftlmetadatarecordslot.Family(1)
		if len(input) > 0 && input[0]&1 != 0 {
			family = ftlmetadatarecordslot.EraseIntent
		}
		cutIndex := 55
		if len(input) > 1 {
			cutIndex = int(input[1] % 56)
		}
		cut := observationCuts()[cutIndex]
		var writeErr error
		if family == ftlmetadatarecordslot.Mapping {
			record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 3, Physical: 0, CompletedErases: 7}
			device, _, writeErr = ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut(cut))
		} else {
			intent := ftleraseroleevidence.RetainedIntent{Sequence: 2, Block: 1, CompletedErases: 9, Stale: []bool{true, false}}
			device, _, writeErr = ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, intent, ftlnandrelocation.Cut(cut))
		}
		if writeErr != nil {
			t.Fatal(writeErr)
		}
		before := device.Snapshot()
		got, err := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
		if err != nil {
			t.Fatal(err)
		}
		wantState, wantFamily := observationForCut(cut, family)
		if got.Slot.State != wantState || got.Slot.Family != wantFamily || got.CompletedErases != 0 || !sameSnapshot(device.Snapshot(), before) {
			t.Fatalf("observation differs from cut model: %+v cut=%+v", got, cut)
		}
		if family == ftlmetadatarecordslot.EraseIntent && wantFamily == ftlmetadatarecordslot.EraseIntent {
			got.Slot.EraseIntent.Stale[0] = false
			again, againErr := ObserveMetadataRecord(device, layout, ledger, profile, 1, 0)
			if againErr != nil || !again.Slot.EraseIntent.Stale[0] {
				t.Fatalf("read mask aliases media: %+v/%v", again, againErr)
			}
		}
	})
}

func observationCuts() []nandpageprogramcuts.Cut {
	cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
	for prefix := 0; prefix <= 52; prefix++ {
		cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
	}
	return append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
}

func observationForCut(cut nandpageprogramcuts.Cut, family ftlmetadatarecordslot.Family) (ftlmappingrecordpage.SlotState, ftlmetadatarecordslot.Family) {
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
		return ftlmappingrecordpage.Erased, ftlmetadatarecordslot.NoRecord
	case nandpageprogramcuts.AfterPrefix:
		return ftlmappingrecordpage.Spent, ftlmetadatarecordslot.NoRecord
	case nandpageprogramcuts.AfterMedia, nandpageprogramcuts.Complete:
		return ftlmappingrecordpage.Committed, family
	default:
		return ftlmappingrecordpage.SlotState(255), ftlmetadatarecordslot.Family(255)
	}
}

func observationFamilyName(family ftlmetadatarecordslot.Family) string {
	if family == ftlmetadatarecordslot.Mapping {
		return "mapping"
	}
	return "erase-intent"
}

func itoa(value int) string {
	const digits = "0123456789"
	if value < 10 {
		return string(digits[value])
	}
	return string(digits[value/10]) + string(digits[value%10])
}
