package ftlcheckpointbankselection

import (
	"encoding/binary"
	"errors"
	"fmt"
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
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestUnsignedGenerationSelectionAndMixedRankRules(t *testing.T) {
	layout := selectionLayout(t)
	cases := []struct {
		name       string
		genA, genB uint64
		seqA, seqB uint64
		wantBank   ftlmetadatacheckpointlayout.Bank
		wantErr    error
	}{
		{"newer B full uint64", 1, ^uint64(0), 4, 5, ftlmetadatacheckpointlayout.BankB, nil},
		{"newer A full uint64", ^uint64(0), 1, 9, 9, ftlmetadatacheckpointlayout.BankA, nil},
		{"same rank allowed", 7, 8, 5, 5, ftlmetadatacheckpointlayout.BankB, nil},
		{"newer rank advances", 7, 8, 5, 6, ftlmetadatacheckpointlayout.BankB, nil},
		{"newer rank regresses", 7, 8, 6, 5, 0, ErrMixedSequenceRegression},
		{"equal generation", 8, 8, 4, 5, 0, ErrAmbiguousGeneration},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			media, expectedA, expectedB := twoCandidateMedia(t, layout, tc.genA, tc.seqA, tc.genB, tc.seqB, 3, 3)
			candidate, err := Select(layout, mapReader(media, nil))
			if tc.wantErr != nil {
				if !reflect.DeepEqual(candidate, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, tc.wantErr) {
					t.Fatalf("Select = %#v %v; want zero, %v", candidate, err, tc.wantErr)
				}
				return
			}
			want := expectedA
			if tc.wantBank == ftlmetadatacheckpointlayout.BankB {
				want = expectedB
			}
			if err != nil || !reflect.DeepEqual(candidate, want) {
				t.Fatalf("Select = %#v %v; want bank %d candidate %#v", candidate, err, tc.wantBank, want)
			}
		})
	}
}

func TestGeometryMismatchPrecedesGenerationAmbiguity(t *testing.T) {
	layout := selectionLayout(t)
	media, _, _ := twoCandidateMedia(t, layout, 5, 0, 5, 0, 2, 3)
	candidate, err := Select(layout, mapReader(media, nil))
	if !reflect.DeepEqual(candidate, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, ErrGeometryMismatch) {
		t.Fatalf("Select = %#v %v; want geometry mismatch", candidate, err)
	}
}

func TestSoleCandidateAndNoAuthorityForErasedAndSpentBanks(t *testing.T) {
	layout := selectionLayout(t)
	for _, absence := range []string{"erased", "spent"} {
		t.Run(absence, func(t *testing.T) {
			media, expectedA, _ := twoCandidateMedia(t, layout, 3, 0, 4, 0, 3, 3)
			reservationB, _ := reserveBank(t, layout, ftlmetadatacheckpointlayout.BankB, 16)
			state := erasedPage()
			if absence == "spent" {
				outcome, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, state, erasedBytes(ftlcheckpointauthoritypage.SlotSize), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
				if err != nil || outcome.Acknowledged || !outcome.State.Programmed {
					t.Fatalf("spent transition = %#v %v", outcome, err)
				}
				state = outcome.State
			}
			media[reservationB.Fragments[0]] = state
			candidate, err := Select(layout, mapReader(media, nil))
			if err != nil || !reflect.DeepEqual(candidate, expectedA) {
				t.Fatalf("sole bank A = %#v %v", candidate, err)
			}
			for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
				reservation, _ := reserveBank(t, layout, bank, 16)
				media[reservation.Fragments[0]] = state
			}
			candidate, err = Select(layout, mapReader(media, nil))
			if !reflect.DeepEqual(candidate, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, ErrNoAuthority) {
				t.Fatalf("no authorities = %#v %v", candidate, err)
			}
		})
	}
	for _, targetBank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		for _, absence := range []string{"erased authority", "spent authority"} {
			t.Run(fmt.Sprintf("bank-%d-%s", targetBank, absence), func(t *testing.T) {
				media, _, _ := twoCandidateMedia(t, layout, 3, 0, 4, 0, 3, 3)
				reservation, _ := reserveBank(t, layout, targetBank, 16)
				state := erasedPage()
				if absence == "spent authority" {
					outcome, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, state, erasedBytes(ftlcheckpointauthoritypage.SlotSize), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
					if err != nil || outcome.Acknowledged || !outcome.State.Programmed {
						t.Fatalf("spent authority transition = %#v %v", outcome, err)
					}
					state = outcome.State
				}
				media[reservation.Authority] = state
				other := ftlmetadatacheckpointlayout.BankA
				if targetBank == other {
					other = ftlmetadatacheckpointlayout.BankB
				}
				otherReservation, _ := reserveBank(t, layout, other, 16)
				media[otherReservation.Fragments[0]] = erasedPage()
				got, err := Select(layout, mapReader(media, nil))
				if !reflect.DeepEqual(got, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, ErrNoAuthority) {
					t.Fatalf("no committed authority at target bank => %#v %v", got, err)
				}
			})
		}
	}
}

func TestSoleBankBCandidate(t *testing.T) {
	layout := selectionLayout(t)
	media, _, expectedB := twoCandidateMedia(t, layout, 3, 0, ^uint64(0), ^uint64(0), 3, 3)
	reservationA, err := reserveBank(t, layout, ftlmetadatacheckpointlayout.BankA, 16)
	if err != nil {
		t.Fatal(err)
	}
	media[reservationA.Fragments[0]] = erasedPage()
	got, err := Select(layout, mapReader(media, nil))
	if err != nil || !reflect.DeepEqual(got, expectedB) {
		t.Fatalf("sole bank B = %#v %v; want %#v", got, err, expectedB)
	}
}

func TestReadOrderAndHardErrorsAtEachBankPosition(t *testing.T) {
	layout := selectionLayout(t)
	media, _, _ := twoCandidateMedia(t, layout, 1, 4, 2, 5, 3, 3)
	resA, _ := reserveBank(t, layout, ftlmetadatacheckpointlayout.BankA, 68)
	resB, _ := reserveBank(t, layout, ftlmetadatacheckpointlayout.BankB, 68)
	wantTrace := []ftlmetadatacheckpointlayout.Slot{resA.Fragments[0], resA.Authority, resA.Fragments[1], resB.Fragments[0], resB.Authority, resB.Fragments[1]}
	var trace []ftlmetadatacheckpointlayout.Slot
	if _, err := Select(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	}); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("read trace = %#v; want %#v", trace, wantTrace)
	}
	failure := errors.New("exact page read failure")
	for failIndex, failAt := range wantTrace {
		calls := 0
		candidate, err := Select(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			current := calls
			calls++
			if current == failIndex {
				return nandpageprogramcuts.PageState{}, failure
			}
			return clonePage(media[slot]), nil
		})
		if !reflect.DeepEqual(candidate, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, failure) || calls != failIndex+1 {
			t.Fatalf("read fault at %v => %#v %v calls=%d", failAt, candidate, err, calls)
		}
	}
}

func TestInvalidBankCandidateRefusalIsNotFallback(t *testing.T) {
	layout := selectionLayout(t)
	media, _, _ := twoCandidateMedia(t, layout, 1, 4, 2, 5, 3, 3)
	resA, _ := reserveBank(t, layout, ftlmetadatacheckpointlayout.BankA, 68)
	resB, _ := reserveBank(t, layout, ftlmetadatacheckpointlayout.BankB, 68)
	page := media[resA.Authority]
	page.Bytes[52] = 1
	media[resA.Authority] = page
	var trace []ftlmetadatacheckpointlayout.Slot
	candidate, err := Select(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	})
	wantTrace := []ftlmetadatacheckpointlayout.Slot{resA.Fragments[0], resA.Authority}
	if !reflect.DeepEqual(candidate, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, ftlmappingrecordpage.ErrCommitMarker) || !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("invalid A must stop before B: %#v %v trace=%v want=%v Bfirst=%v", candidate, err, trace, wantTrace, resB.Fragments[0])
	}
	media, _, _ = twoCandidateMedia(t, layout, 1, 4, 2, 5, 3, 3)
	page = media[resB.Authority]
	page.Bytes[48] ^= 1
	media[resB.Authority] = page
	trace = nil
	candidate, err = Select(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	})
	if !reflect.DeepEqual(candidate, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, ftlcheckpointbankauthority.ErrChecksum) || len(trace) != len(resA.Fragments)+3 {
		t.Fatalf("invalid B authority must fail after A: %#v %v trace=%v", candidate, err, trace)
	}
}

func TestCleanOlderGenerationControl(t *testing.T) {
	layout := selectionLayout(t)
	media, expectedA, _ := twoCandidateMedia(t, layout, 20, 5, 10, 4, 3, 3)
	got, err := Select(layout, mapReader(media, nil))
	if err != nil || !reflect.DeepEqual(got, expectedA) {
		t.Fatalf("higher unsigned generation must be selected: %#v %v", got, err)
	}
}

func TestCleanReadErrorControl(t *testing.T) {
	layout := selectionLayout(t)
	media, _, _ := twoCandidateMedia(t, layout, 1, 4, 2, 5, 3, 3)
	resB, _ := reserveBank(t, layout, ftlmetadatacheckpointlayout.BankB, 68)
	failure := errors.New("bank B read error")
	reads := 0
	got, err := Select(layout, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		if slot == resB.Authority {
			return nandpageprogramcuts.PageState{}, failure
		}
		return clonePage(media[slot]), nil
	})
	if !reflect.DeepEqual(got, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, failure) || reads != 5 {
		t.Fatalf("bank B read failure was not preserved: %#v %v reads=%d", got, err, reads)
	}
}

func FuzzSelect(f *testing.F) {
	seeds := [][]byte{
		{1, 2, 3, 4},
		{0xff, 0xff, 0xff, 0xff},
		{9, 1, 8, 7},
		{2, 6, 2, 6},
	}
	for _, seed := range seeds {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 4 {
			return
		}
		genA := uint64(input[0])
		genB := uint64(input[1])
		if genA == 0 {
			genA = 1
		}
		if genB == 0 {
			genB = 1
		}
		seqA := uint64(input[2])
		seqB := uint64(input[3])
		layout := selectionLayout(t)
		media, candidateA, candidateB := twoCandidateMedia(t, layout, genA, seqA, genB, seqB, 3, 3)
		got, err := Select(layout, mapReader(media, nil))
		want := ftlcheckpointbankreader.Candidate{}
		var wantErr error
		switch {
		case genA == genB:
			wantErr = ErrAmbiguousGeneration
		case genA > genB && seqA < seqB, genB > genA && seqB < seqA:
			wantErr = ErrMixedSequenceRegression
		case genA > genB:
			want = candidateA
		default:
			want = candidateB
		}
		if wantErr != nil {
			if !reflect.DeepEqual(got, ftlcheckpointbankreader.Candidate{}) || !errors.Is(err, wantErr) {
				t.Fatalf("Select(%d,%d,%d,%d) = %#v %v; want zero, %v", genA, seqA, genB, seqB, got, err, wantErr)
			}
			return
		}
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("Select(%d,%d,%d,%d) = %#v %v; want %#v", genA, seqA, genB, seqB, got, err, want)
		}
	})
}

func twoCandidateMedia(t testing.TB, layout ftlmetadatacheckpointlayout.Layout, genA, seqA, genB, seqB uint64, physA, physB int64) (map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, ftlcheckpointbankreader.Candidate, ftlcheckpointbankreader.Candidate) {
	t.Helper()
	media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState)
	a := writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankA, genA, seqA, 1, physA)
	b := writeCandidate(t, layout, ftlmetadatacheckpointlayout.BankB, genB, seqB, 1, physB)
	for slot, page := range a.pages {
		media[slot] = page
	}
	for slot, page := range b.pages {
		media[slot] = page
	}
	return media, a.candidate, b.candidate
}

type writtenCandidate struct {
	pages     map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState
	candidate ftlcheckpointbankreader.Candidate
}

func writeCandidate(t testing.TB, layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, generation, sequence uint64, logical, physical int64) writtenCandidate {
	t.Helper()
	checkpoint := ftlmetadatacheckpointrecord.Record{LogicalPages: logical, PhysicalPages: physical}
	if sequence != 0 {
		mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: 0, Physical: 1}
		checkpoint.HasLast = true
		checkpoint.Last = ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: mapping}
		checkpoint.Owners = []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 1, PublicationSequence: sequence}}
	}
	frame, err := ftlmetadatacheckpointrecord.Encode(checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := layout.Reserve(bank, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	packed, err := ftlmetadatacheckpointfragments.Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	pages := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState)
	for index, payload := range packed {
		outcome, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(), payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
		if err != nil || outcome.Acknowledged || !outcome.State.Programmed {
			t.Fatalf("fragment write = %#v %v", outcome, err)
		}
		pages[reservation.Fragments[index]] = outcome.State
	}
	authority := ftlcheckpointbankauthority.Record{Bank: uint8(bank), Generation: generation, MixedSequence: sequence, CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:])}
	authorityPage, err := ftlcheckpointauthoritypage.Program(erasedPage(), authority, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || authorityPage.Acknowledged || !authorityPage.State.Programmed {
		t.Fatalf("authority write = %#v %v", authorityPage, err)
	}
	pages[reservation.Authority] = authorityPage.State
	candidate, found, err := ftlcheckpointbankreader.Read(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(pages[slot]), nil
	})
	if err != nil || !found {
		t.Fatalf("reader fixture invalid: found=%v err=%v", found, err)
	}
	return writtenCandidate{pages: pages, candidate: candidate}
}

func selectionLayout(t testing.TB) ftlmetadatacheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(5, 2, []int64{1, 2, 3, 4})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatacheckpointlayout.New(metadata, []int64{1, 3}, []int64{2, 4})
	if err != nil {
		t.Fatal(err)
	}
	return layout
}

func reserveBank(t testing.TB, layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, frameBytes int64) (ftlmetadatacheckpointlayout.Reservation, error) {
	t.Helper()
	return layout.Reserve(bank, frameBytes, 0)
}

func mapReader(media map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, calls *[]ftlmetadatacheckpointlayout.Slot) ftlcheckpointbankreader.ReadPage {
	return func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if calls != nil {
			*calls = append(*calls, slot)
		}
		page, ok := media[slot]
		if !ok {
			return erasedPage(), nil
		}
		return clonePage(page), nil
	}
}

func clonePage(page nandpageprogramcuts.PageState) nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: erasedBytes(ftlcheckpointauthoritypage.SlotSize)}
}

func erasedBytes(size int) []byte {
	bytes := make([]byte, size)
	for i := range bytes {
		bytes[i] = 0xff
	}
	return bytes
}
