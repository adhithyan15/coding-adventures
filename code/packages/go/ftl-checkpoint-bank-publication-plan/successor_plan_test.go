package ftlcheckpointbankpublicationplan

import (
	"encoding/binary"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func successorSnapshot() ftlcheckpointrecord.Record {
	last := ftlmetadatarecordslot.Observation{
		State:  ftlmappingrecordpage.Committed,
		Family: ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{
			Kind: ftlmappingrecord.Publish, Sequence: 6, Logical: 0, Physical: 2,
		},
	}
	return ftlcheckpointrecord.Record{
		LogicalPages:  2,
		PhysicalPages: 4,
		HasLast:       true,
		Last:          last,
		Owners:        []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 2, PublicationSequence: 6}},
	}
}

func TestComposeSuccessorPreservesFragmentsAndExactCoordinates(t *testing.T) {
	cases := []struct {
		pagesPerBlock int64
		snapshot      ftlcheckpointrecord.Record
		suffixSlots   int64
	}{
		{3, emptySnapshot(), 1},
		{16, successorSnapshot(), 3},
		{25, func() ftlcheckpointrecord.Record {
			frame := checkpointGoldenFrames(t)["full-64-owner-frame"]
			snapshot, err := ftlcheckpointrecord.Decode(frame)
			if err != nil {
				t.Fatal(err)
			}
			return snapshot
		}(), 0},
	}
	for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		for index, test := range cases {
			t.Run(string(rune('A'+bank))+"/case"+string(rune('0'+index)), func(t *testing.T) {
				area := testArea(t, test.pagesPerBlock)
				legacy, err := Compose(area, bank, 8, test.snapshot, test.suffixSlots)
				if err != nil {
					t.Fatal(err)
				}
				predecessor := Predecessor{Generation: 7, LeadErases: 19}
				successor, err := ComposeSuccessor(area, bank, 8, test.snapshot, test.suffixSlots, predecessor)
				if err != nil {
					t.Fatal(err)
				}
				frame, err := ftlcheckpointrecord.Encode(test.snapshot)
				if err != nil {
					t.Fatal(err)
				}
				reservation, err := area.Reserve(bank, int64(len(frame)), test.suffixSlots)
				if err != nil {
					t.Fatal(err)
				}
				fragments, err := ftlcheckpointfragments.Pack(frame)
				if err != nil {
					t.Fatal(err)
				}
				if len(successor.Writes) != len(fragments)+1 || len(legacy.Writes) != len(successor.Writes) || len(successor.Suffix) != len(reservation.Suffix) || !reflect.DeepEqual(successor.Suffix, legacy.Suffix) {
					t.Fatalf("plan shape differs: v1 writes/suffix=%d/%d, v2=%d/%d, expected=%d/%d", len(legacy.Writes), len(legacy.Suffix), len(successor.Writes), len(successor.Suffix), len(fragments)+1, len(reservation.Suffix))
				}
				for suffixIndex := range reservation.Suffix {
					if successor.Suffix[suffixIndex] != reservation.Suffix[suffixIndex] {
						t.Fatalf("suffix %d = %#v, want %#v", suffixIndex, successor.Suffix[suffixIndex], reservation.Suffix[suffixIndex])
					}
				}
				for fragmentIndex, expected := range fragments {
					if successor.Writes[fragmentIndex].Slot != reservation.Fragments[fragmentIndex] || successor.Writes[fragmentIndex].Payload != expected || successor.Writes[fragmentIndex] != legacy.Writes[fragmentIndex] {
						t.Fatalf("fragment %d changed: v1=%#v v2=%#v want %v/%x", fragmentIndex, legacy.Writes[fragmentIndex], successor.Writes[fragmentIndex], reservation.Fragments[fragmentIndex], expected)
					}
				}
				if successor.Writes[len(successor.Writes)-1].Slot != reservation.Authority || legacy.Writes[len(legacy.Writes)-1].Slot != reservation.Authority {
					t.Fatalf("authority is not last at reserved slot: v1=%#v v2=%#v", legacy.Writes, successor.Writes)
				}
				if successor.Writes[len(successor.Writes)-1].Payload == legacy.Writes[len(legacy.Writes)-1].Payload {
					t.Fatal("version-two authority matched the legacy v1 bytes")
				}
				mixedSequence := uint64(0)
				if test.snapshot.HasLast {
					cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(test.snapshot.Last)
					if err != nil {
						t.Fatal(err)
					}
					mixedSequence, _ = cursor.LastSequence()
				}
				expectedAuthority := ftlcheckpointbankauthority.Record{
					Bank: uint8(bank), Generation: 8, MixedSequence: mixedSequence,
					CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:]),
				}
				expectedSlot, err := ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
					Authority: expectedAuthority, PredecessorGeneration: predecessor.Generation, PredecessorLeadErases: predecessor.LeadErases,
				})
				if err != nil {
					t.Fatal(err)
				}
				if successor.Writes[len(successor.Writes)-1].Payload != expectedSlot {
					t.Fatalf("successor authority bytes = %x, want exact v2 slot %x", successor.Writes[len(successor.Writes)-1].Payload, expectedSlot)
				}
				binding, state, err := ftlcheckpointauthoritypage.InspectVersioned(nandpageprogramcuts.PageState{Bytes: expectedSlot[:], Programmed: true})
				if err != nil || state != ftlmappingrecordpage.Committed || binding.Authority != expectedAuthority || binding.PredecessorGeneration != predecessor.Generation || binding.PredecessorLeadErases != predecessor.LeadErases {
					t.Fatalf("versioned binding = %#v state %v err %v", binding, state, err)
				}
			})
		}
	}
}

func TestCleanSuccessorAuthorityLastControl(t *testing.T) {
	area := testArea(t, 5)
	plan, err := ComposeSuccessor(area, ftlcheckpointlayout.BankA, 9, emptySnapshot(), 2, Predecessor{Generation: 8, LeadErases: 3})
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := area.Reserve(ftlcheckpointlayout.BankA, 16, 2)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Writes) != 2 || plan.Writes[0].Slot != reservation.Fragments[0] || plan.Writes[1].Slot != reservation.Authority {
		t.Fatalf("successor authority must be final write: %#v", plan.Writes)
	}
}

func TestCleanSuccessorAuthorityRetainsPredecessorWearControl(t *testing.T) {
	plan, err := ComposeSuccessor(testArea(t, 4), ftlcheckpointlayout.BankB, 9, emptySnapshot(), 0, Predecessor{Generation: 8, LeadErases: 23})
	if err != nil {
		t.Fatal(err)
	}
	authority := plan.Writes[len(plan.Writes)-1].Payload
	binding, state, err := ftlcheckpointauthoritypage.InspectVersioned(nandpageprogramcuts.PageState{Bytes: authority[:], Programmed: true})
	if err != nil || state != ftlmappingrecordpage.Committed || binding.Authority.Bank != 1 || binding.PredecessorGeneration != 8 || binding.PredecessorLeadErases != 23 {
		t.Fatalf("successor authority lost predecessor wear: %#v %v %v", binding, state, err)
	}
}

func TestComposeSuccessorPreservesLowerValidationOrder(t *testing.T) {
	maxErase := ftlmappingrecord.MaxCompletedErases
	for _, test := range []struct {
		name       string
		bank       ftlcheckpointlayout.Bank
		generation uint64
		snapshot   ftlcheckpointrecord.Record
		suffix     int64
		pred       Predecessor
		want       error
	}{
		{"snapshot before bank and predecessor", ftlcheckpointlayout.Bank(7), 0, ftlcheckpointrecord.Record{LogicalPages: 0, PhysicalPages: 4}, -1, Predecessor{}, ftlpagemap.ErrInvalidGeometry},
		{"reservation before predecessor", ftlcheckpointlayout.Bank(7), 0, emptySnapshot(), -1, Predecessor{}, ftlcheckpointlayout.ErrInvalidBank},
		{"capacity before predecessor", ftlcheckpointlayout.BankA, 0, emptySnapshot(), 2, Predecessor{}, ftlcheckpointlayout.ErrInsufficientSpace},
		{"authority generation first", ftlcheckpointlayout.BankA, 0, emptySnapshot(), 0, Predecessor{}, ftlcheckpointbankauthority.ErrGeneration},
		{"required predecessor generation", ftlcheckpointlayout.BankA, 8, emptySnapshot(), 0, Predecessor{LeadErases: 1}, ftlcheckpointbankauthority.ErrPredecessorGeneration},
		{"adjacency before erase count", ftlcheckpointlayout.BankA, 8, emptySnapshot(), 0, Predecessor{Generation: 6, LeadErases: maxErase + 1}, ftlcheckpointbankauthority.ErrGenerationAdjacency},
		{"portable erase ceiling", ftlcheckpointlayout.BankA, 8, emptySnapshot(), 0, Predecessor{Generation: 7, LeadErases: maxErase + 1}, ftlcheckpointbankauthority.ErrPredecessorEraseCount},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := ComposeSuccessor(testArea(t, 3), test.bank, test.generation, test.snapshot, test.suffix, test.pred)
			if !reflect.DeepEqual(got, Plan{}) || err != test.want {
				t.Fatalf("ComposeSuccessor=%#v err=%v want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestReadVersionedRecognizesSuccessorAtAuthorityCompletion(t *testing.T) {
	area := testArea(t, 5)
	plan, err := ComposeSuccessor(area, ftlcheckpointlayout.BankB, 9, successorSnapshot(), 0, Predecessor{Generation: 8, LeadErases: 3})
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := area.Reserve(ftlcheckpointlayout.BankB, int64(lenMustEncode(t, successorSnapshot())), 0)
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name      string
		cut       nandpageprogramcuts.Cut
		wantFound bool
		wantAck   bool
	}{
		{"before accept", nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept}, false, false},
		{"marker absent", nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: ftlcheckpointauthoritypage.SlotSize - 1}, false, false},
		{"lost acknowledgement", nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}, true, false},
		{"complete", nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}, true, true},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			media := make(map[ftlcheckpointlayout.Slot]nandpageprogramcuts.PageState)
			for index, write := range plan.Writes {
				cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}
				if index == len(plan.Writes)-1 {
					cut = test.cut
				}
				outcome, err := nandpageprogramcuts.Apply(ftlcheckpointfragments.SlotSize, erasedPage(), write.Payload[:], cut)
				if err != nil {
					t.Fatal(err)
				}
				if index == len(plan.Writes)-1 && outcome.Acknowledged != test.wantAck {
					t.Fatalf("authority acknowledgement=%t want %t", outcome.Acknowledged, test.wantAck)
				}
				media[write.Slot] = outcome.State
			}
			read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				if page, ok := media[slot]; ok {
					return page, nil
				}
				return erasedPage(), nil
			}
			got, found, err := ftlcheckpointbankreader.ReadVersioned(area, ftlcheckpointlayout.BankB, read)
			if err != nil || found != test.wantFound {
				t.Fatalf("ReadVersioned=%#v found=%t err=%v want found=%t", got, found, err, test.wantFound)
			}
			if test.wantFound && (got.Authority.Generation != 9 || got.PredecessorGeneration != 8 || got.PredecessorLeadErases != 3 || got.Authority.MixedSequence != 6) {
				t.Fatalf("ReadVersioned lost successor binding: %#v", got)
			}
			if !test.wantFound && !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) {
				t.Fatalf("noncommitted authority returned candidate: %#v", got)
			}
			if len(plan.Writes) != len(reservation.Fragments)+1 || plan.Writes[len(plan.Writes)-1].Slot != reservation.Authority {
				t.Fatalf("authority not placed after exact fragment set: %#v", plan.Writes)
			}
		})
	}
}

func lenMustEncode(t testing.TB, snapshot ftlcheckpointrecord.Record) int {
	t.Helper()
	frame, err := ftlcheckpointrecord.Encode(snapshot)
	if err != nil {
		t.Fatal(err)
	}
	return len(frame)
}

func FuzzComposeSuccessor(f *testing.F) {
	for _, seed := range []struct {
		pages uint8
		bankB bool
		gen   uint64
		pred  uint64
		wear  uint64
		slots int8
	}{
		{3, false, 2, 1, 0, 0}, {16, true, 9, 8, 7, 2}, {25, false, 100, 99, 23, 0},
		{3, true, 1, 1, 0, -1}, {4, false, 0, 0, 0, 0},
	} {
		f.Add(seed.pages, seed.bankB, seed.gen, seed.pred, seed.wear, seed.slots)
	}
	f.Fuzz(func(t *testing.T, pageByte uint8, bankB bool, generation, predecessorGeneration, wear uint64, suffixByte int8) {
		pages := int64(pageByte%24 + 3)
		bank := ftlcheckpointlayout.BankA
		if bankB {
			bank = ftlcheckpointlayout.BankB
		}
		snapshot := successorSnapshot()
		slots := int64(suffixByte)
		area := testArea(t, pages)
		legacy, legacyErr := Compose(area, bank, generation, snapshot, slots)
		pred := Predecessor{Generation: predecessorGeneration, LeadErases: wear}
		got, err := ComposeSuccessor(area, bank, generation, snapshot, slots, pred)
		if legacyErr != nil {
			if !reflect.DeepEqual(got, Plan{}) || err != legacyErr {
				t.Fatalf("successor precedence=%#v %v want zero/%v", got, err, legacyErr)
			}
			return
		}
		validPred := generation > 1 && predecessorGeneration == generation-1 && wear <= ftlmappingrecord.MaxCompletedErases
		if !validPred {
			if err == nil || !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("invalid predecessor accepted: %#v %v", got, err)
			}
			return
		}
		if err != nil || len(got.Writes) != len(legacy.Writes) || !reflect.DeepEqual(got.Suffix, legacy.Suffix) {
			t.Fatalf("valid successor differs in shape: %#v %v v1 %#v %v", got, err, legacy, legacyErr)
		}
		for index := 0; index < len(got.Writes)-1; index++ {
			if got.Writes[index] != legacy.Writes[index] {
				t.Fatalf("fragment changed at %d", index)
			}
		}
	})
}
