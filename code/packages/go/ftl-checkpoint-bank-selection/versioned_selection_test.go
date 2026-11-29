package ftlcheckpointbankselection

import (
	"encoding/binary"
	"errors"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatacheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestSelectVersionedAfterEveryPredecessorLeadErasePrefix(t *testing.T) {
	layout, pagesPerBlock := selectionWideLayout(t)
	for _, predecessorBank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		successorBank := ftlmetadatacheckpointlayout.BankB
		if predecessorBank == ftlmetadatacheckpointlayout.BankB {
			successorBank = ftlmetadatacheckpointlayout.BankA
		}
		media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState)
		old := writeCandidate(t, layout, predecessorBank, 7, 0, 3, 4)
		for slot, page := range old.pages {
			media[slot] = page
		}
		newCandidate, successorPages, _ := writeVersionedCandidate(t, layout, successorBank, checkpointRecord(3, 4, 0), 8, 7, 2)
		for slot, page := range successorPages {
			media[slot] = page
		}
		reservation, err := layout.Reserve(predecessorBank, int64(len(encodedCheckpoint(t, checkpointRecord(3, 4, 0)))), 0)
		if err != nil {
			t.Fatal(err)
		}
		leading := reservation.Fragments[0]
		initial := blockForLeadingPage(leading, media[leading], pagesPerBlock, 2)
		for prefix := 0; prefix < pagesPerBlock; prefix++ {
			erased, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 10, initial, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
			if err != nil || erased.Acknowledged || !erased.Block.IncompleteErase {
				t.Fatalf("bank %d prefix %d erase = %#v, %v", predecessorBank, prefix, erased, err)
			}
			readTrace := make([]ftlmetadatacheckpointlayout.Slot, 0)
			observeTrace := make([]ftlmetadatacheckpointlayout.Slot, 0)
			selected, err := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				readTrace = append(readTrace, slot)
				if slot.Block == leading.Block {
					return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
				}
				return clonePage(media[slot]), nil
			}, func(slot ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
				observeTrace = append(observeTrace, slot)
				if slot != leading {
					return LeadEraseObservation{}, errors.New("wrong observed leading slot")
				}
				return LeadEraseObservation{CompletedErases: erased.Block.CompletedErases, IncompleteErase: erased.Block.IncompleteErase}, nil
			})
			if err != nil || !reflect.DeepEqual(selected, newCandidate) {
				t.Fatalf("bank %d prefix %d selected=%#v err=%v, want %#v", predecessorBank, prefix, selected, err, newCandidate)
			}
			otherReservation, err := layout.Reserve(successorBank, int64(len(encodedCheckpoint(t, checkpointRecord(3, 4, 0)))), 0)
			if err != nil {
				t.Fatal(err)
			}
			wantReads := []ftlmetadatacheckpointlayout.Slot{leading, otherReservation.Fragments[0], otherReservation.Authority}
			if predecessorBank == ftlmetadatacheckpointlayout.BankB {
				wantReads = []ftlmetadatacheckpointlayout.Slot{otherReservation.Fragments[0], otherReservation.Authority, leading}
			}
			if !reflect.DeepEqual(readTrace, wantReads) || !reflect.DeepEqual(observeTrace, []ftlmetadatacheckpointlayout.Slot{leading}) {
				t.Fatalf("bank %d prefix %d read=%v observe=%v; want %v then [%v]", predecessorBank, prefix, readTrace, observeTrace, wantReads, leading)
			}
		}
	}
}

func TestSelectVersionedDefersOnlyExactLeadingIncompleteRefusal(t *testing.T) {
	layout, pagesPerBlock := selectionWideLayout(t)
	old := writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankA, 7, 0, 3, 4)
	_, newPages, _ := writeVersionedCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, checkpointRecord(3, 4, 0), 8, 7, 2)
	media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState)
	for slot, page := range old.pages {
		media[slot] = page
	}
	for slot, page := range newPages {
		media[slot] = page
	}
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(encodedCheckpoint(t, checkpointRecord(3, 4, 0)))), 0)
	leading := reservation.Fragments[0]
	initial := blockForLeadingPage(leading, media[leading], pagesPerBlock, 2)
	partial, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 10, initial, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	media[leading] = nandpageprogramcuts.PageState{Bytes: partial.Block.Pages[int(leading.Page)].Bytes, Programmed: partial.Block.Pages[int(leading.Page)].Programmed}
	wrappedIncomplete := errors.Join(ftlmetadataslotreader.ErrIncompleteErase)

	for _, test := range []struct {
		name       string
		read       ftlcheckpointbankreader.ReadPage
		observe    ObserveLeadErase
		wantReads  int
		wantObs    int
		wantSelect ftlcheckpointbankreader.VersionedCandidate
		wantErr    error
	}{
		{
			name: "wrapped sentinel is hard",
			read: func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				if slot == leading {
					return nandpageprogramcuts.PageState{}, wrappedIncomplete
				}
				return clonePage(media[slot]), nil
			},
			observe: func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
				return LeadEraseObservation{CompletedErases: 2, IncompleteErase: true}, nil
			},
			wantReads: 1, wantErr: wrappedIncomplete,
		},
		{
			name: "observer mismatch preserves original refusal",
			read: func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				if slot == leading {
					return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
				}
				return clonePage(media[slot]), nil
			},
			observe: func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
				return LeadEraseObservation{CompletedErases: 3, IncompleteErase: true}, nil
			},
			wantReads: 3, wantObs: 1, wantErr: ftlmetadataslotreader.ErrIncompleteErase,
		},
		{
			name: "observer error preserves original refusal",
			read: func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				if slot == leading {
					return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
				}
				return clonePage(media[slot]), nil
			},
			observe: func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
				return LeadEraseObservation{}, errors.New("observer unavailable")
			},
			wantReads: 3, wantObs: 1, wantErr: ftlmetadataslotreader.ErrIncompleteErase,
		},
	} {
		t.Run(test.name, func(t *testing.T) {
			reads, observes := 0, 0
			read := test.read
			observe := test.observe
			got, gotErr := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				reads++
				return read(slot)
			}, func(slot ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
				observes++
				return observe(slot)
			})
			if !reflect.DeepEqual(got, test.wantSelect) || gotErr != test.wantErr || reads != test.wantReads || observes != test.wantObs {
				t.Fatalf("selection = %#v %v reads=%d observes=%d", got, gotErr, reads, observes)
			}
		})
	}

	// A hard fault at the leading read is never interpreted as an erase cut.
	hard := errors.New("hard leading read error")
	reads, observes := 0, 0
	got, gotErr := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		if slot == leading {
			return nandpageprogramcuts.PageState{}, hard
		}
		return clonePage(media[slot]), nil
	}, func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observes++
		return LeadEraseObservation{CompletedErases: 2, IncompleteErase: true}, nil
	})
	if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || !errors.Is(gotErr, hard) || reads != 1 || observes != 0 {
		t.Fatalf("hard leading fault = %#v %v reads=%d observes=%d", got, gotErr, reads, observes)
	}

	// A later fragment refusal with the same sentinel is not eligible for deferral.
	long := checkpointWithOwners(t, 3, 4, 3)
	longCandidate, longPages, _ := writeVersionedCandidate(t, layout, ftlmetadatacheckpointlayout.BankA, long, 8, 7, 2)
	_, laterBankPages, _ := writeVersionedCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, checkpointRecord(3, 4, 0), 9, 8, 2)
	for slot, page := range laterBankPages {
		longPages[slot] = page
	}
	longReservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(encodedCheckpoint(t, long))), 0)
	lateSlot := longReservation.Fragments[1]
	reads, observes = 0, 0
	got, gotErr = SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		if slot == lateSlot {
			return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
		}
		return clonePage(longPages[slot]), nil
	}, func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observes++
		return LeadEraseObservation{CompletedErases: 2, IncompleteErase: true}, nil
	})
	if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || gotErr != ftlmetadataslotreader.ErrIncompleteErase || reads != 3 || observes != 0 || longCandidate.Authority.Generation != 8 {
		t.Fatalf("later incomplete refusal was deferred: %#v %v reads=%d observes=%d", got, gotErr, reads, observes)
	}
}

func TestSelectVersionedRejectsMismatchedLeadEraseCount(t *testing.T) {
	layout, _ := selectionWideLayout(t)
	old := writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankA, 7, 0, 3, 4)
	_, newer, _ := writeVersionedCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, checkpointRecord(3, 4, 0), 8, 7, 2)
	media := copyPages(old.pages)
	for slot, page := range newer {
		media[slot] = page
	}
	leading, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, 16, 0)
	reads, observes := 0, 0
	got, err := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		if slot == leading.Fragments[0] {
			return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
		}
		return clonePage(media[slot]), nil
	}, func(slot ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observes++
		if slot != leading.Fragments[0] {
			return LeadEraseObservation{}, errors.New("wrong leading page")
		}
		return LeadEraseObservation{CompletedErases: 3, IncompleteErase: true}, nil
	})
	if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || err != ftlmetadataslotreader.ErrIncompleteErase || reads != 3 || observes != 1 {
		t.Fatalf("wrong erase count refusal: candidate=%#v err=%v reads=%d observes=%d", got, err, reads, observes)
	}
}

func TestSelectVersionedRejectsV1AsEraseSuccessor(t *testing.T) {
	layout, _ := selectionWideLayout(t)
	legacy := writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, 8, 0, 3, 4)
	leading, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, 16, 0)
	reads, observes := 0, 0
	got, err := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		if slot == leading.Fragments[0] {
			return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
		}
		return clonePage(legacy.pages[slot]), nil
	}, func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observes++
		return LeadEraseObservation{CompletedErases: 0, IncompleteErase: true}, nil
	})
	if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || err != ftlmetadataslotreader.ErrIncompleteErase || reads != 3 || observes != 0 {
		t.Fatalf("v1 must not authorize predecessor erase: candidate=%#v err=%v reads=%d observes=%d", got, err, reads, observes)
	}
}

func TestSelectVersionedTwoIncompleteBanksKeepFirstRefusal(t *testing.T) {
	layout, _ := selectionWideLayout(t)
	reserveA, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, 16, 0)
	reserveB, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankB, 16, 0)
	reads, observes := 0, 0
	got, err := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		if slot == reserveA.Fragments[0] || slot == reserveB.Fragments[0] {
			return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
		}
		return erasedPage(), nil
	}, func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observes++
		return LeadEraseObservation{CompletedErases: 2, IncompleteErase: true}, nil
	})
	if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || err != ftlmetadataslotreader.ErrIncompleteErase || reads != 2 || observes != 0 {
		t.Fatalf("two incomplete banks = %#v err=%v reads=%d observes=%d", got, err, reads, observes)
	}
}

func TestSelectVersionedInvalidInputsDoNotRead(t *testing.T) {
	var reads, observes int
	read := func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		return erasedPage(), nil
	}
	observe := func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observes++
		return LeadEraseObservation{}, nil
	}
	if got, err := SelectVersioned(ftlmetadatacheckpointlayout.Layout{}, read, observe); !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || !errors.Is(err, ftlmetadatacheckpointlayout.ErrUnconfigured) || reads != 0 || observes != 0 {
		t.Fatalf("zero layout = %#v %v reads=%d observes=%d", got, err, reads, observes)
	}
	layout, _ := selectionWideLayout(t)
	if got, gotErr := SelectVersioned(layout, nil, observe); !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || !errors.Is(gotErr, ftlcheckpointbankreader.ErrNilReader) || reads != 0 || observes != 0 {
		t.Fatalf("nil reader = %#v %v reads=%d observes=%d", got, gotErr, reads, observes)
	}
}

func TestSelectVersionedRequiresSuccessorAndActualEraseAgreement(t *testing.T) {
	layout, pagesPerBlock := selectionWideLayout(t)
	for _, oppositeVersioned := range []bool{false, true} {
		for _, prefix := range []int{0, 2} {
			old := writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankA, 7, 0, 3, 4)
			media := copyPages(old.pages)
			reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, 16, 0)
			leading := reservation.Fragments[0]
			initial := blockForLeadingPage(leading, media[leading], pagesPerBlock, 2)
			cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 10, initial, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
			if err != nil {
				t.Fatal(err)
			}
			media[leading] = nandpageprogramcuts.PageState{Bytes: cut.Block.Pages[int(leading.Page)].Bytes, Programmed: cut.Block.Pages[int(leading.Page)].Programmed}
			var expected ftlcheckpointbankreader.VersionedCandidate
			if oppositeVersioned {
				var pages map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState
				expected, pages, _ = writeVersionedCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, checkpointRecord(3, 4, 0), 8, 7, 2)
				for slot, page := range pages {
					media[slot] = page
				}
			} else {
				for slot, page := range writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, 8, 0, 3, 4).pages {
					media[slot] = page
				}
			}
			observeCalls := 0
			got, gotErr := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				if slot == leading {
					return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
				}
				return clonePage(media[slot]), nil
			}, func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
				observeCalls++
				return LeadEraseObservation{CompletedErases: cut.Block.CompletedErases, IncompleteErase: cut.Block.IncompleteErase}, nil
			})
			if oppositeVersioned {
				if gotErr != nil || !reflect.DeepEqual(got, expected) || observeCalls != 1 {
					t.Fatalf("v2 counterpart prefix=%d => %#v %v observe=%d want %#v", prefix, got, gotErr, observeCalls, expected)
				}
			} else if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || gotErr != ftlmetadataslotreader.ErrIncompleteErase || observeCalls != 0 {
				t.Fatalf("opposite v2=%v prefix=%d => %#v %v observe=%d", oppositeVersioned, prefix, got, gotErr, observeCalls)
			}
		}
	}
}

func TestSelectVersionedCompletedLostAckNeedsNoEraseObservation(t *testing.T) {
	layout, pagesPerBlock := selectionWideLayout(t)
	old := writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankA, 7, 0, 3, 4)
	newCandidate, newPages, _ := writeVersionedCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, checkpointRecord(3, 4, 0), 8, 7, 2)
	media := copyPages(old.pages)
	for slot, page := range newPages {
		media[slot] = page
	}
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, 16, 0)
	leading := reservation.Fragments[0]
	block := blockForLeadingPage(leading, media[leading], pagesPerBlock, 2)
	cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 10, block, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || cut.Acknowledged || cut.Block.IncompleteErase || cut.Block.CompletedErases != 3 {
		t.Fatalf("AfterMedia erase = %#v %v", cut, err)
	}
	media[leading] = nandpageprogramcuts.PageState{Bytes: cut.Block.Pages[int(leading.Page)].Bytes, Programmed: cut.Block.Pages[int(leading.Page)].Programmed}
	observeCalls := 0
	got, gotErr := SelectVersioned(layout, mapReader(media, nil), func(ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
		observeCalls++
		return LeadEraseObservation{}, nil
	})
	if gotErr != nil || !reflect.DeepEqual(got, newCandidate) || observeCalls != 0 {
		t.Fatalf("completed lost-ack select = %#v %v observe=%d", got, gotErr, observeCalls)
	}
}

func TestSelectVersionedPreservesNormalSelectionErrors(t *testing.T) {
	layout, _ := selectionWideLayout(t)
	// The lower fixture writes v1 candidates with actual lost-ack NAND bytes;
	// version-two success has already been exercised by the positive cut cases.
	for _, tc := range []struct {
		name         string
		genA, genB   uint64
		physA, physB int64
		want         error
	}{
		{"equal generations", 8, 8, 4, 4, ErrAmbiguousGeneration},
		{"geometry mismatch precedes generation", 8, 8, 3, 4, ErrGeometryMismatch},
		{"mixed watermark regression", 7, 8, 4, 4, ErrMixedSequenceRegression},
	} {
		t.Run(tc.name, func(t *testing.T) {
			seqA, seqB := uint64(0), uint64(0)
			if tc.want == ErrMixedSequenceRegression {
				seqA, seqB = 5, 4
			}
			media, _, _ := twoCandidateMedia(t, layout, tc.genA, seqA, tc.genB, seqB, tc.physA, tc.physB)
			got, err := SelectVersioned(layout, mapReader(media, nil), nil)
			if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || !errors.Is(err, tc.want) {
				t.Fatalf("SelectVersioned = %#v %v, want %v", got, err, tc.want)
			}
		})
	}
}

func FuzzSelectVersioned(f *testing.F) {
	for _, seed := range []struct {
		failedBank bool
		prefix     uint8
		wear       uint8
		observed   bool
	}{
		{false, 0, 2, true}, {false, 3, 2, true}, {true, 1, 2, true},
		{false, 1, 3, true}, {true, 2, 2, false}, {true, 0, 0, true},
	} {
		f.Add(seed.failedBank, seed.prefix, seed.wear, seed.observed)
	}
	layout, pagesPerBlock := selectionWideLayout(f)
	type fixture struct {
		predecessorBank ftlmetadatacheckpointlayout.Bank
		successor       ftlcheckpointbankreader.VersionedCandidate
		media           map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState
		leading         ftlmetadatacheckpointlayout.Slot
	}
	fixtures := [2]fixture{}
	for index, predecessorBank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		successorBank := ftlmetadatacheckpointlayout.BankB
		if predecessorBank == ftlmetadatacheckpointlayout.BankB {
			successorBank = ftlmetadatacheckpointlayout.BankA
		}
		old := writeCandidate(f, layout, predecessorBank, 7, 0, 3, 4)
		successor, successorPages, _ := writeVersionedCandidate(f, layout, successorBank, checkpointRecord(3, 4, 0), 8, 7, 2)
		media := copyPages(old.pages)
		for slot, page := range successorPages {
			media[slot] = page
		}
		reservation, err := layout.Reserve(predecessorBank, 16, 0)
		if err != nil {
			f.Fatal(err)
		}
		fixtures[index] = fixture{predecessorBank: predecessorBank, successor: successor, media: media, leading: reservation.Fragments[0]}
	}
	f.Fuzz(func(t *testing.T, failedBank bool, prefixByte, actualWear uint8, observerIncomplete bool) {
		selectedFixture := fixtures[0]
		if failedBank {
			selectedFixture = fixtures[1]
		}
		leading := selectedFixture.leading
		wear := uint64(actualWear) % 255
		initial := blockForLeadingPage(leading, selectedFixture.media[leading], pagesPerBlock, wear)
		prefix := int(prefixByte) % pagesPerBlock
		cut, err := nandblockerasecuts.Apply(ftlcheckpointauthoritypage.SlotSize, 255, initial, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: prefix})
		if err != nil {
			t.Fatal(err)
		}
		reads, observations := 0, 0
		got, gotErr := SelectVersioned(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			reads++
			if slot == leading {
				return nandpageprogramcuts.PageState{}, ftlmetadataslotreader.ErrIncompleteErase
			}
			return clonePage(selectedFixture.media[slot]), nil
		}, func(slot ftlmetadatacheckpointlayout.Slot) (LeadEraseObservation, error) {
			observations++
			if slot != leading {
				return LeadEraseObservation{}, errors.New("wrong observed slot")
			}
			return LeadEraseObservation{CompletedErases: cut.Block.CompletedErases, IncompleteErase: observerIncomplete}, nil
		})
		if observerIncomplete && wear == selectedFixture.successor.PredecessorLeadErases {
			if gotErr != nil || !reflect.DeepEqual(got, selectedFixture.successor) || observations != 1 {
				t.Fatalf("matching cut => %#v %v observations=%d", got, gotErr, observations)
			}
		} else if !reflect.DeepEqual(got, ftlcheckpointbankreader.VersionedCandidate{}) || gotErr != ftlmetadataslotreader.ErrIncompleteErase || observations != 1 {
			t.Fatalf("mismatching cut => %#v %v observations=%d reads=%d", got, gotErr, observations, reads)
		}
	})
}

func writeVersionedCandidate(t testing.TB, layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, checkpoint ftlmetadatacheckpointrecord.Record, generation, predecessorGeneration, predecessorErases uint64) (ftlcheckpointbankreader.VersionedCandidate, map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, ftlmetadatacheckpointlayout.Reservation) {
	t.Helper()
	frame := encodedCheckpoint(t, checkpoint)
	reservation, err := layout.Reserve(bank, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	packed, err := ftlmetadatacheckpointfragments.Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, len(packed)+1)
	for index, fragment := range packed {
		written, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(), fragment[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
		if err != nil {
			t.Fatal(err)
		}
		media[reservation.Fragments[index]] = written.State
	}
	authority := ftlcheckpointbankauthority.Record{
		Bank: uint8(bank), Generation: generation,
		MixedSequence: checkpointSequence(t, checkpoint), CheckpointLength: uint32(len(frame)),
		CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlmetadatacheckpointrecord.ChecksumSize:]),
	}
	slot, err := ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
		Authority: authority, PredecessorGeneration: predecessorGeneration, PredecessorLeadErases: predecessorErases,
	})
	if err != nil {
		t.Fatal(err)
	}
	written, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Authority] = written.State
	candidate, found, err := ftlcheckpointbankreader.ReadVersioned(layout, bank, mapReader(media, nil))
	if err != nil || !found {
		t.Fatalf("versioned reader fixture: candidate=%#v found=%v err=%v", candidate, found, err)
	}
	return candidate, media, reservation
}

func checkpointRecord(logicalPages, physicalPages int64, sequence uint64) ftlmetadatacheckpointrecord.Record {
	if sequence == 0 {
		return ftlmetadatacheckpointrecord.Record{LogicalPages: logicalPages, PhysicalPages: physicalPages}
	}
	last := ftlmetadatarecordslot.Observation{
		State:   ftlmappingrecordpage.Committed,
		Family:  ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: 0, Physical: 1},
	}
	return ftlmetadatacheckpointrecord.Record{
		LogicalPages: logicalPages, PhysicalPages: physicalPages, Last: last, HasLast: true,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 1, PublicationSequence: sequence}},
	}
}

func checkpointWithOwners(t testing.TB, logicalPages, physicalPages int64, count int) ftlmetadatacheckpointrecord.Record {
	t.Helper()
	owners := make([]ftlmappingreplayowners.Owner, count)
	for i := range owners {
		owners[i] = ftlmappingreplayowners.Owner{Logical: int64(i), Physical: int64(i), PublicationSequence: uint64(i + 1)}
	}
	last := ftlmetadatarecordslot.Observation{
		State:  ftlmappingrecordpage.Committed,
		Family: ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{
			Kind: ftlmappingrecord.Publish, Sequence: uint64(count),
			Logical: int64(count - 1), Physical: int64(count - 1),
		},
	}
	return ftlmetadatacheckpointrecord.Record{LogicalPages: logicalPages, PhysicalPages: physicalPages, Last: last, HasLast: true, Owners: owners}
}

func encodedCheckpoint(t testing.TB, checkpoint ftlmetadatacheckpointrecord.Record) []byte {
	t.Helper()
	frame, err := ftlmetadatacheckpointrecord.Encode(checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func checkpointSequence(t testing.TB, checkpoint ftlmetadatacheckpointrecord.Record) uint64 {
	t.Helper()
	if !checkpoint.HasLast {
		return 0
	}
	return checkpoint.Last.Mapping.Sequence
}

func selectionWideLayout(t testing.TB) (ftlmetadatacheckpointlayout.Layout, int) {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(5, 4, []int64{1, 2, 3, 4})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatacheckpointlayout.New(metadata, []int64{1, 3}, []int64{2, 4})
	if err != nil {
		t.Fatal(err)
	}
	return layout, 4
}

func blockForLeadingPage(slot ftlmetadatacheckpointlayout.Slot, page nandpageprogramcuts.PageState, pagesPerBlock int, completed uint64) nandblockerasecuts.Block {
	block := nandblockerasecuts.Block{Pages: make([]nandblockerasecuts.Page, pagesPerBlock), CompletedErases: completed}
	for index := range block.Pages {
		block.Pages[index] = nandblockerasecuts.Page{Bytes: erasedBytes(ftlcheckpointauthoritypage.SlotSize)}
	}
	block.Pages[int(slot.Page)] = nandblockerasecuts.Page{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	return block
}

func copyPages(source map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState) map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState {
	copy := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, len(source))
	for slot, page := range source {
		copy[slot] = clonePage(page)
	}
	return copy
}
