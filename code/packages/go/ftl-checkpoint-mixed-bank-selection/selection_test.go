package ftlcheckpointmixedbankselection

import (
	"encoding/binary"
	"errors"
	"math"
	"reflect"
	"testing"

	ftlauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-selection"
	ftlleaderase "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlmixedbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-mixed-bank-reader"
	ftlcheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftllayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlleadcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-lead-checkpoint-record"
	ftlmixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
	nandcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var errReadInjected = errors.New("injected mixed bank read refusal")

type authVersion uint8

const (
	authorityV1 authVersion = 1
	authorityV2 authVersion = 2
)

type media map[ftlcheckpointlayout.Slot]nandcuts.PageState

func newLayout(t testing.TB) ftlcheckpointlayout.Layout {
	t.Helper()
	reserved := make([]int64, 127)
	bankA := make([]int64, 63)
	bankB := make([]int64, 64)
	for i := range reserved {
		reserved[i] = int64(i)
	}
	for i := range bankA {
		bankA[i] = int64(i * 2)
	}
	for i := range bankB {
		bankB[i] = int64(i*2 + 1)
	}
	bankB[len(bankB)-1] = 126
	metadata, err := ftllayout.New(128, 1, reserved)
	if err != nil {
		t.Fatal(err)
	}
	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	return area
}

func makeFrame(t testing.TB, bank ftlcheckpointlayout.Bank, version authVersion, generation, sequence uint64, logical, physical int64) []byte {
	t.Helper()
	if version == authorityV1 {
		frame, err := ftlcheckpointrecord.Encode(ftlcheckpointrecord.Record{LogicalPages: logical, PhysicalPages: physical})
		if err != nil {
			t.Fatal(err)
		}
		return frame
	}
	frame, err := ftlleadcheckpoint.Encode(ftlleadcheckpoint.Record{
		LogicalPages: logical, PhysicalPages: physical,
		Last: ftlleaderase.Record{
			Bank: uint8(bank), Block: int64(bank), Sequence: sequence,
			SuccessorGeneration: generation, Stale: []bool{true},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func installCandidate(t testing.TB, area ftlcheckpointlayout.Layout, pages media, bank ftlcheckpointlayout.Bank, version authVersion, generation, sequence uint64, logical, physical int64, authorityCut nandcuts.Cut) (ftlcheckpointlayout.Reservation, ftlmixedbankreader.Candidate, bool) {
	t.Helper()
	frame := makeFrame(t, bank, version, generation, sequence, logical, physical)
	checkpoint, err := ftlmixedcheckpoint.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := area.Reserve(bank, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	for index, slot := range reservation.Fragments {
		payload := erased(ftlcheckpointfragments.SlotSize)
		start := index * ftlcheckpointfragments.PayloadSize
		end := start + ftlcheckpointfragments.PayloadSize
		if end > len(frame) {
			end = len(frame)
		}
		copy(payload, frame[start:end])
		payload[ftlcheckpointfragments.PayloadSize] = 0
		programmed, err := nandcuts.Apply(ftlcheckpointfragments.SlotSize, erasedPage(ftlcheckpointfragments.SlotSize), payload, nandcuts.Cut{Kind: nandcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		pages[slot] = programmed.State
	}
	authority := ftlbankauthority.Record{
		Bank: uint8(bank), Generation: generation, MixedSequence: checkpoint.MixedSequence,
		CheckpointLength:   uint32(len(frame)),
		CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:]),
	}
	var slot [ftlauthoritypage.SlotSize]byte
	if version == authorityV1 {
		slot, err = ftlauthoritypage.EncodeSlot(authority)
	} else {
		slot, err = ftlauthoritypage.EncodeSuccessorSlot(ftlbankauthority.Successor{
			Authority: authority, PredecessorGeneration: generation - 1, PredecessorLeadErases: 17,
		})
	}
	if err != nil {
		t.Fatal(err)
	}
	outcome, err := nandcuts.Apply(ftlauthoritypage.SlotSize, erasedPage(ftlauthoritypage.SlotSize), slot[:], authorityCut)
	if err != nil {
		t.Fatal(err)
	}
	pages[reservation.Authority] = outcome.State
	candidate, found, err := ftlmixedbankreader.Read(area, bank, pages.read)
	if err != nil {
		t.Fatalf("fixture candidate rejected: found=%t err=%v", found, err)
	}
	if !found {
		return reservation, ftlmixedbankreader.Candidate{}, outcome.Acknowledged
	}
	return reservation, candidate, outcome.Acknowledged
}

func (p media) read(slot ftlcheckpointlayout.Slot) (nandcuts.PageState, error) {
	page, ok := p[slot]
	if !ok {
		return erasedPage(ftlauthoritypage.SlotSize), nil
	}
	return nandcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}, nil
}

func erased(size int) []byte {
	result := make([]byte, size)
	for i := range result {
		result[i] = 0xff
	}
	return result
}

func erasedPage(size int) nandcuts.PageState { return nandcuts.PageState{Bytes: erased(size)} }

func bankSlots(t testing.TB, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, frameLength int64) []ftlcheckpointlayout.Slot {
	t.Helper()
	reservation, err := area.Reserve(bank, frameLength, 0)
	if err != nil {
		t.Fatal(err)
	}
	slots := []ftlcheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}
	return append(slots, reservation.Fragments[1:]...)
}

func TestSelectMixedFormatsBothOrientationsAndGenerationOrders(t *testing.T) {
	for _, tc := range []struct {
		name       string
		bank       ftlcheckpointlayout.Bank
		version    authVersion
		generation uint64
		sequence   uint64
		wantBank   ftlcheckpointlayout.Bank
		wantErr    error
	}{
		{"legacy-A-v2-B-newer", ftlcheckpointlayout.BankB, authorityV2, 11, 5, ftlcheckpointlayout.BankB, nil},
		{"v2-A-newer-legacy-B", ftlcheckpointlayout.BankA, authorityV2, 11, 5, ftlcheckpointlayout.BankA, nil},
		{"legacy-A-newer-v2-B-regresses", ftlcheckpointlayout.BankB, authorityV2, 9, 5, 0, ftlbankselection.ErrMixedSequenceRegression},
		{"v2-A-regresses-legacy-B-newer", ftlcheckpointlayout.BankA, authorityV2, 9, 5, 0, ftlbankselection.ErrMixedSequenceRegression},
	} {
		t.Run(tc.name, func(t *testing.T) {
			area := newLayout(t)
			pages := make(media)
			var a, b ftlmixedbankreader.Candidate
			var aReservation, bReservation ftlcheckpointlayout.Reservation
			if tc.bank == ftlcheckpointlayout.BankB {
				aReservation, a, _ = installCandidate(t, area, pages, ftlcheckpointlayout.BankA, authorityV1, 10, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
				bReservation, b, _ = installCandidate(t, area, pages, ftlcheckpointlayout.BankB, tc.version, tc.generation, tc.sequence, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
			} else {
				aReservation, a, _ = installCandidate(t, area, pages, ftlcheckpointlayout.BankA, tc.version, tc.generation, tc.sequence, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
				bReservation, b, _ = installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV1, 10, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
			}
			var trace []ftlcheckpointlayout.Slot
			got, err := Select(area, func(slot ftlcheckpointlayout.Slot) (nandcuts.PageState, error) {
				trace = append(trace, slot)
				return pages.read(slot)
			})
			if tc.wantErr != nil {
				if !reflect.DeepEqual(got, ftlmixedbankreader.Candidate{}) || err != tc.wantErr {
					t.Fatalf("regressing candidate=%#v err=%v", got, err)
				}
				return
			}
			if err != nil {
				t.Fatal(err)
			}
			want := a
			if tc.wantBank == ftlcheckpointlayout.BankB {
				want = b
			}
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("selected=%#v want=%#v", got, want)
			}
			wantTrace := append(bankSlots(t, area, ftlcheckpointlayout.BankA, int64(len(frameForCandidate(t, a)))), bankSlots(t, area, ftlcheckpointlayout.BankB, int64(len(frameForCandidate(t, b))))...)
			if !reflect.DeepEqual(trace, wantTrace) {
				t.Fatalf("read trace=%v want=%v reservations A=%v B=%v", trace, wantTrace, aReservation, bReservation)
			}
		})
	}
}

func frameForCandidate(t testing.TB, candidate ftlmixedbankreader.Candidate) []byte {
	t.Helper()
	var frame []byte
	var err error
	if candidate.Checkpoint.Version == ftlmixedcheckpoint.Legacy {
		frame, err = ftlcheckpointrecord.Encode(candidate.Checkpoint.Legacy)
	} else {
		frame, err = ftlleadcheckpoint.Encode(candidate.Checkpoint.Lead)
	}
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func TestSelectFirstReaderRefusalAndExactErrorOrdering(t *testing.T) {
	area := newLayout(t)
	pages := make(media)
	installCandidate(t, area, pages, ftlcheckpointlayout.BankA, authorityV1, 10, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	_, _, _ = installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV2, 11, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	aFrame := makeFrame(t, ftlcheckpointlayout.BankA, authorityV1, 10, 0, 2, 4)
	aFirst := bankSlots(t, area, ftlcheckpointlayout.BankA, int64(len(aFrame)))[0]
	bFrame := makeFrame(t, ftlcheckpointlayout.BankB, authorityV2, 11, 5, 2, 4)
	bFirst := bankSlots(t, area, ftlcheckpointlayout.BankB, int64(len(bFrame)))[0]
	for _, tc := range []struct {
		name      string
		fail      ftlcheckpointlayout.Slot
		wantTrace []ftlcheckpointlayout.Slot
	}{
		{"first-bank-error-precedes-valid-younger", aFirst, []ftlcheckpointlayout.Slot{aFirst}},
		{"second-bank-error-preserved", bFirst, append(bankSlots(t, area, ftlcheckpointlayout.BankA, int64(len(aFrame))), bFirst)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			got, err := Select(area, func(slot ftlcheckpointlayout.Slot) (nandcuts.PageState, error) {
				trace = append(trace, slot)
				if slot == tc.fail {
					return nandcuts.PageState{}, errReadInjected
				}
				return pages.read(slot)
			})
			if !reflect.DeepEqual(got, ftlmixedbankreader.Candidate{}) || err != errReadInjected || !reflect.DeepEqual(trace, tc.wantTrace) {
				t.Fatalf("Select=%#v err=%v trace=%v want exact err and trace=%v", got, err, trace, tc.wantTrace)
			}
		})
	}
}

func TestSelectNoAuthorityAndSingleCandidate(t *testing.T) {
	area := newLayout(t)
	for _, tc := range []struct {
		name    string
		add     bool
		wantErr error
	}{{"no authority", false, ftlbankselection.ErrNoAuthority}, {"one bank", true, nil}} {
		t.Run(tc.name, func(t *testing.T) {
			pages := make(media)
			var want ftlmixedbankreader.Candidate
			if tc.add {
				_, want, _ = installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV2, 11, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
			}
			got, err := Select(area, pages.read)
			if err != tc.wantErr || !reflect.DeepEqual(got, want) {
				t.Fatalf("Select=%#v err=%v want=%#v/%v", got, err, want, tc.wantErr)
			}
		})
	}
}

func TestSelectReturnsDetachedTypedCandidate(t *testing.T) {
	area := newLayout(t)
	pages := make(media)
	_, want, _ := installCandidate(t, area, pages, ftlcheckpointlayout.BankA, authorityV2, 11, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	var scratch []byte
	got, err := Select(area, func(slot ftlcheckpointlayout.Slot) (nandcuts.PageState, error) {
		page, _ := pages.read(slot)
		if scratch == nil {
			scratch = make([]byte, len(page.Bytes))
		}
		copy(scratch, page.Bytes)
		return nandcuts.PageState{Bytes: scratch, Programmed: page.Programmed}, nil
	})
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("candidate=%#v err=%v", got, err)
	}
	for i := range scratch {
		scratch[i] ^= 0xff
	}
	for slot, page := range pages {
		for i := range page.Bytes {
			page.Bytes[i] = 0
		}
		pages[slot] = page
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatal("selected candidate aliases callback storage or media")
	}
}

func TestSelectAuthorityPrefixAndLostAcknowledgement(t *testing.T) {
	for _, version := range []authVersion{authorityV1, authorityV2} {
		sequence := uint64(0)
		if version == authorityV2 {
			sequence = 5
		}
		for prefix := 0; prefix < ftlauthoritypage.SlotSize; prefix++ {
			area := newLayout(t)
			pages := make(media)
			installCandidate(t, area, pages, ftlcheckpointlayout.BankA, version, 10, sequence, 2, 4, nandcuts.Cut{Kind: nandcuts.AfterPrefix, PrefixBytes: prefix})
			_, older, _ := installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV1, 9, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
			got, err := Select(area, pages.read)
			if err != nil || !reflect.DeepEqual(got, older) {
				t.Fatalf("version=%d prefix=%d selected=%#v err=%v want older %#v", version, prefix, got, err, older)
			}
		}
		area := newLayout(t)
		pages := make(media)
		_, durable, acknowledged := installCandidate(t, area, pages, ftlcheckpointlayout.BankA, version, 10, sequence, 2, 4, nandcuts.Cut{Kind: nandcuts.AfterMedia})
		if acknowledged {
			t.Fatal("after-media cut unexpectedly acknowledged")
		}
		_, older, _ := installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV1, 9, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
		got, err := Select(area, pages.read)
		if err != nil || !reflect.DeepEqual(got, durable) || reflect.DeepEqual(got, older) {
			t.Fatalf("durable lost-ack candidate=%#v err=%v", got, err)
		}
	}
}

func TestSelectRejectsChooserPrecedence(t *testing.T) {
	area := newLayout(t)
	pages := make(media)
	installCandidate(t, area, pages, ftlcheckpointlayout.BankA, authorityV1, 10, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV2, 10, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	got, err := Select(area, pages.read)
	if !reflect.DeepEqual(got, ftlmixedbankreader.Candidate{}) || err != ftlbankselection.ErrAmbiguousGeneration {
		t.Fatalf("equal generation=%#v err=%v", got, err)
	}

	pages = make(media)
	installCandidate(t, area, pages, ftlcheckpointlayout.BankA, authorityV1, 11, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV2, 10, 5, 3, 6, nandcuts.Cut{Kind: nandcuts.Complete})
	got, err = Select(area, pages.read)
	if !reflect.DeepEqual(got, ftlmixedbankreader.Candidate{}) || err != ftlbankselection.ErrGeometryMismatch {
		t.Fatalf("geometry mismatch=%#v err=%v", got, err)
	}
}

func TestCleanSelectPreservesFirstBankErrorControl(t *testing.T) {
	area := newLayout(t)
	pages := make(media)
	installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV2, 11, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	a := bankSlots(t, area, ftlcheckpointlayout.BankA, int64(len(makeFrame(t, ftlcheckpointlayout.BankA, authorityV1, 10, 0, 2, 4))))[0]
	var trace []ftlcheckpointlayout.Slot
	got, err := Select(area, func(slot ftlcheckpointlayout.Slot) (nandcuts.PageState, error) {
		trace = append(trace, slot)
		if slot == a {
			return nandcuts.PageState{}, errReadInjected
		}
		return pages.read(slot)
	})
	if !reflect.DeepEqual(got, ftlmixedbankreader.Candidate{}) || err != errReadInjected || !reflect.DeepEqual(trace, []ftlcheckpointlayout.Slot{a}) {
		t.Fatalf("first bank error must stop before B: %#v %v trace=%v", got, err, trace)
	}
}

func TestCleanSelectWaitsForSecondBankBeforeChoosingControl(t *testing.T) {
	area := newLayout(t)
	pages := make(media)
	_, want, _ := installCandidate(t, area, pages, ftlcheckpointlayout.BankA, authorityV2, 12, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	installCandidate(t, area, pages, ftlcheckpointlayout.BankB, authorityV1, 9, 0, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
	bSlots := bankSlots(t, area, ftlcheckpointlayout.BankB, int64(len(makeFrame(t, ftlcheckpointlayout.BankB, authorityV1, 9, 0, 2, 4))))
	var trace []ftlcheckpointlayout.Slot
	got, err := Select(area, func(slot ftlcheckpointlayout.Slot) (nandcuts.PageState, error) {
		trace = append(trace, slot)
		return pages.read(slot)
	})
	if err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("selection=%#v err=%v", got, err)
	}
	wantTrace := append(bankSlots(t, area, ftlcheckpointlayout.BankA, int64(len(makeFrame(t, ftlcheckpointlayout.BankA, authorityV2, 12, 5, 2, 4)))), bSlots...)
	if !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("expected A fully before B: trace=%v want=%v", trace, wantTrace)
	}
}

func FuzzSelectMixedBankModel(f *testing.F) {
	seed := func(presence, versionA, versionB byte, generationA, generationB uint64) []byte {
		input := make([]byte, 19)
		input[0], input[1], input[2] = presence, versionA-1, versionB-1
		binary.LittleEndian.PutUint64(input[3:11], generationA)
		binary.LittleEndian.PutUint64(input[11:19], generationB)
		return input
	}
	for _, input := range [][]byte{
		seed(0, 1, 1, 0, 0),
		seed(3, 1, 1, 9, 10),
		seed(3, 2, 1, 12, 9),
		seed(3, 1, 2, 12, 11),
		seed(2, 1, 2, 0, math.MaxUint64),
	} {
		f.Add(input)
	}
	area := newLayout(f)
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 19 {
			return
		}
		hasA, hasB := input[0]&1 != 0, input[0]&2 != 0
		verA, verB := authVersion(input[1]%2+1), authVersion(input[2]%2+1)
		genA, genB := binary.LittleEndian.Uint64(input[3:11]), binary.LittleEndian.Uint64(input[11:19])
		if hasA && genA == 0 {
			genA = 1
		}
		if hasB && genB == 0 {
			genB = 1
		}
		if verA == authorityV2 && genA < 2 {
			genA = 2
		}
		if verB == authorityV2 && genB < 2 {
			genB = 2
		}
		pages := make(media)
		if hasA {
			installCandidate(t, area, pages, ftlcheckpointlayout.BankA, verA, genA, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
		}
		if hasB {
			installCandidate(t, area, pages, ftlcheckpointlayout.BankB, verB, genB, 5, 2, 4, nandcuts.Cut{Kind: nandcuts.Complete})
		}
		got, err := Select(area, pages.read)
		wantBank, wantErr := modelChoose(hasA, verA, genA, hasB, verB, genB)
		if wantErr != nil {
			if err != wantErr || !reflect.DeepEqual(got, ftlmixedbankreader.Candidate{}) {
				t.Fatalf("Select=%#v/%v model err=%v", got, err, wantErr)
			}
			return
		}
		if err != nil {
			t.Fatalf("Select refusal %v, model bank %d", err, wantBank)
		}
		selected, found, readErr := ftlmixedbankreader.Read(area, wantBank, pages.read)
		if readErr != nil || !found || !reflect.DeepEqual(got, selected) {
			t.Fatalf("selected=%#v err=%v model=%#v/%t/%v", got, err, selected, found, readErr)
		}
	})
}

func modelChoose(hasA bool, versionA authVersion, generationA uint64, hasB bool, versionB authVersion, generationB uint64) (ftlcheckpointlayout.Bank, error) {
	if !hasA && !hasB {
		return 0, ftlbankselection.ErrNoAuthority
	}
	if hasA && !hasB {
		return ftlcheckpointlayout.BankA, nil
	}
	if !hasA && hasB {
		return ftlcheckpointlayout.BankB, nil
	}
	if generationA == generationB {
		return 0, ftlbankselection.ErrAmbiguousGeneration
	}
	sequenceA, sequenceB := uint64(0), uint64(0)
	if versionA == authorityV2 {
		sequenceA = 5
	}
	if versionB == authorityV2 {
		sequenceB = 5
	}
	if generationA > generationB {
		if sequenceA < sequenceB {
			return 0, ftlbankselection.ErrMixedSequenceRegression
		}
		return ftlcheckpointlayout.BankA, nil
	}
	if sequenceB < sequenceA {
		return 0, ftlbankselection.ErrMixedSequenceRegression
	}
	return ftlcheckpointlayout.BankB, nil
}
