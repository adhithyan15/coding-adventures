package ftlcheckpointbankreader

import (
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatacheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type goldenDocument struct {
	Frames []struct {
		Name     string `json:"name"`
		FrameHex string `json:"frame_hex"`
	} `json:"frames"`
}

func TestOneAndManyFragmentBanksReadInReservedOrder(t *testing.T) {
	fixtures := checkpointGoldens(t)
	for _, name := range []string{"empty", "last-loss", "obsolete-intent", "full-64-owner-frame"} {
		t.Run(name, func(t *testing.T) {
			frame := fixtures[name]
			checkpoint, err := ftlmetadatacheckpointrecord.Decode(frame)
			if err != nil {
				t.Fatalf("shared FTLC fixture failed to decode: %v", err)
			}
			layout := bankLayout(t)
			media, reservation, authority := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
			var trace []ftlmetadatacheckpointlayout.Slot
			candidate, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				trace = append(trace, slot)
				return clonePage(media[slot]), nil
			})
			if err != nil || !found || !reflect.DeepEqual(candidate.Authority, authority) || !reflect.DeepEqual(candidate.Checkpoint, checkpoint) {
				t.Fatalf("Read = %#v, found=%v, err=%v", candidate, found, err)
			}
			wantTrace := []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}
			wantTrace = append(wantTrace, reservation.Fragments[1:]...)
			if !reflect.DeepEqual(trace, wantTrace) {
				t.Fatalf("read trace = %#v; want first, authority, remaining fragments %#v", trace, wantTrace)
			}
			if name == "empty" && len(reservation.Fragments) != 1 {
				t.Fatalf("empty checkpoint fragments = %d, want one", len(reservation.Fragments))
			}
			if name == "full-64-owner-frame" {
				if len(reservation.Fragments) < 2 || len(trace) != len(reservation.Fragments)+1 {
					t.Fatalf("max checkpoint did not exercise many fragments: %d", len(reservation.Fragments))
				}
				if reservation.Fragments[1].Block-reservation.Fragments[0].Block != 2 {
					t.Fatalf("bank fixture is not physically interleaved: %#v", reservation.Fragments[:2])
				}
			}
			if name == "last-loss" || name == "obsolete-intent" {
				if !candidate.Checkpoint.HasLast || candidate.Authority.MixedSequence == 0 {
					t.Fatal("stored mixed history lost its nonzero boundary")
				}
			}
		})
	}
}

func TestFirstAndAuthorityErasedOrSpentReturnNoCandidate(t *testing.T) {
	frame := checkpointGoldens(t)["empty"]
	layout := bankLayout(t)
	media, reservation, _ := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	for _, state := range []nandpageprogramcuts.PageState{erasedPage(), {Bytes: erasedBytes(ftlcheckpointauthoritypage.SlotSize), Programmed: true}} {
		var calls []ftlmetadatacheckpointlayout.Slot
		media[reservation.Fragments[0]] = state
		got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			calls = append(calls, slot)
			return clonePage(media[slot]), nil
		})
		if !reflect.DeepEqual(got, Candidate{}) || found || err != nil || !reflect.DeepEqual(calls, []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0]}) {
			t.Fatalf("first fragment state => %#v %v %v calls=%v", got, found, err, calls)
		}
	}
	media, reservation, _ = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	for _, state := range []nandpageprogramcuts.PageState{erasedPage(), {Bytes: erasedBytes(ftlcheckpointauthoritypage.SlotSize), Programmed: true}} {
		media[reservation.Authority] = state
		got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			return clonePage(media[slot]), nil
		})
		if !reflect.DeepEqual(got, Candidate{}) || found || err != nil {
			t.Fatalf("authority state => %#v %v %v", got, found, err)
		}
	}
}

func TestLayoutBankNilReaderAndReadErrorPrecedence(t *testing.T) {
	layout := bankLayout(t)
	if got, found, err := Read(ftlmetadatacheckpointlayout.Layout{}, ftlmetadatacheckpointlayout.BankA, nil); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmetadatacheckpointlayout.ErrUnconfigured) {
		t.Fatalf("layout precedes nil reader: %#v %v %v", got, found, err)
	}
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.Bank(2), nil); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmetadatacheckpointlayout.ErrInvalidBank) {
		t.Fatalf("bank precedes nil reader: %#v %v %v", got, found, err)
	}
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, nil); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ErrNilReader) {
		t.Fatalf("nil reader: %#v %v %v", got, found, err)
	}
	frame := checkpointGoldens(t)["full-64-owner-frame"]
	media, reservation, _ := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	readFailure := errors.New("synthetic read failure")
	positions := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	for failureIndex, failAt := range positions {
		calls := 0
		got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			current := calls
			calls++
			if current == failureIndex {
				return nandpageprogramcuts.PageState{}, readFailure
			}
			return clonePage(media[slot]), nil
		})
		if !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, readFailure) || calls != failureIndex+1 {
			t.Fatalf("read failure at %v => %#v found=%v err=%v calls=%d", failAt, got, found, err, calls)
		}
	}
}

func TestHeaderAndReservationErrorsStopAfterFirstFragment(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	page := fragmentPages(t, frames["empty"])[0]
	page.Bytes[0] = 0
	page.Bytes[52] = 0
	calls := 0
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		return clonePage(page), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmetadatacheckpointrecord.ErrMagic) || calls != 1 {
		t.Fatalf("invalid FTLC magic => %#v %v %v calls=%d", got, found, err, calls)
	}

	metadata, err := ftlmetadatalayout.New(4, 1, []int64{0, 1, 2})
	if err != nil {
		t.Fatal(err)
	}
	small, err := ftlmetadatacheckpointlayout.New(metadata, []int64{0, 1}, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	largeFirst := fragmentPages(t, frames["full-64-owner-frame"])[0]
	calls = 0
	if got, found, err := Read(small, ftlmetadatacheckpointlayout.BankA, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		return clonePage(largeFirst), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmetadatacheckpointlayout.ErrInsufficientSpace) || calls != 1 {
		t.Fatalf("declared width reservation => %#v %v %v calls=%d", got, found, err, calls)
	}
}

func TestBankAndDeclaredWidthAreCheckedBeforeFragments(t *testing.T) {
	frame := checkpointGoldens(t)["empty"]
	layout := bankLayout(t)
	media, reservation, auth := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankB, frame)
	wrongBank := auth
	wrongBank.Bank = uint8(ftlmetadatacheckpointlayout.BankA)
	media[reservation.Authority] = authorityPage(t, wrongBank)
	var trace []ftlmetadatacheckpointlayout.Slot
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankB, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ErrBankMismatch) {
		t.Fatalf("wrong bank authority => %#v %v %v", got, found, err)
	}
	if !reflect.DeepEqual(trace, []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}) {
		t.Fatalf("wrong-bank read continued after authority: %v", trace)
	}
	media, reservation, auth = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	auth.CheckpointLength++
	media[reservation.Authority] = authorityPage(t, auth)
	trace = nil
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ErrCheckpointLengthMismatch) {
		t.Fatalf("wrong width authority => %#v %v %v", got, found, err)
	}
	if !reflect.DeepEqual(trace, []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}) {
		t.Fatalf("wrong-width read continued: %v", trace)
	}
}

func TestTrailerAndMixedSequenceBinding(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	first, second := frames["empty"], make([]byte, len(frames["empty"]))
	copy(second, first)
	second[7] = 3 // valid alternate FTLC physical geometry, same 16-byte width
	recommitFTLC(t, second)
	media, reservation, authority := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, first)
	altPages := fragmentPages(t, second)
	media[reservation.Fragments[0]] = altPages[0]
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ErrCheckpointChecksumMismatch) {
		t.Fatalf("equal-width trailer substitution => %#v %v %v (auth %#v)", got, found, err, authority)
	}
	frame := frames["last-loss"]
	media, reservation, authority = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	authority.MixedSequence++
	media[reservation.Authority] = authorityPage(t, authority)
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ErrMixedSequenceMismatch) {
		t.Fatalf("mixed sequence substitution => %#v %v %v", got, found, err)
	}
}

func TestInvalidFragmentAndAuthorityAreFailClosed(t *testing.T) {
	frame := checkpointGoldens(t)["empty"]
	layout := bankLayout(t)
	media, reservation, _ := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	page := media[reservation.Fragments[0]]
	page.Bytes[0] = 0
	page.Bytes[52] = 1
	media[reservation.Fragments[0]] = page
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmappingrecordpage.ErrCommitMarker) {
		t.Fatalf("invalid first fragment marker => %#v %v %v", got, found, err)
	}
	media, reservation, _ = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	page = media[reservation.Fragments[0]]
	page.Bytes[12] ^= 1
	media[reservation.Fragments[0]] = page
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmetadatacheckpointrecord.ErrChecksum) {
		t.Fatalf("invalid FTLC checksum => %#v %v %v", got, found, err)
	}
	media, reservation, _ = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	page = media[reservation.Authority]
	page.Bytes[48] ^= 1
	media[reservation.Authority] = page
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlcheckpointbankauthority.ErrChecksum) {
		t.Fatalf("invalid authority checksum => %#v %v %v", got, found, err)
	}
	media, reservation, _ = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	page = media[reservation.Authority]
	page.Bytes[0] = 0
	page.Bytes[52] = 1
	media[reservation.Authority] = page
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmappingrecordpage.ErrCommitMarker) {
		t.Fatalf("invalid authority marker => %#v %v %v", got, found, err)
	}
	frame = checkpointGoldens(t)["full-64-owner-frame"]
	media, reservation, _ = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	media[reservation.Fragments[1]] = nandpageprogramcuts.PageState{Bytes: make([]byte, ftlcheckpointauthoritypage.SlotSize+1024), Programmed: true}
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmetadatacheckpointfragments.ErrPageWidth) {
		t.Fatalf("later wrong-width fragment => %#v %v %v", got, found, err)
	}
	media, reservation, _ = makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	media[reservation.Fragments[1]] = erasedPage()
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, Candidate{}) || found || !errors.Is(err, ftlmetadatacheckpointfragments.ErrUncommittedFragment) {
		t.Fatalf("later uncommitted fragment => %#v %v %v", got, found, err)
	}
}

func TestReaderBufferReuseAndCandidateOwnership(t *testing.T) {
	frame := checkpointGoldens(t)["obsolete-intent"]
	layout := bankLayout(t)
	media, _, _ := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankB, frame)
	shared := make([]byte, ftlcheckpointauthoritypage.SlotSize)
	var trace []ftlmetadatacheckpointlayout.Slot
	candidate, found, err := Read(layout, ftlmetadatacheckpointlayout.BankB, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		page := media[slot]
		copy(shared, page.Bytes)
		return nandpageprogramcuts.PageState{Bytes: shared, Programmed: page.Programmed}, nil
	})
	if err != nil || !found || !candidate.Checkpoint.HasLast || len(candidate.Checkpoint.Last.EraseIntent.Stale) == 0 {
		t.Fatalf("reused-buffer read = %#v %v %v", candidate, found, err)
	}
	want := candidate.Checkpoint.Last.EraseIntent.Stale[0]
	for _, page := range media {
		for index := range page.Bytes {
			page.Bytes[index] ^= 0xff
		}
	}
	if candidate.Checkpoint.Last.EraseIntent.Stale[0] != want || len(trace) < 3 {
		t.Fatal("candidate retained reusable media storage or lost trace")
	}
}

func TestProgrammedLostAcknowledgementsRemainReadable(t *testing.T) {
	frame := checkpointGoldens(t)["last-loss"]
	layout := bankLayout(t)
	media, reservation, authority := makeBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame)
	if _, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	}); err != nil || !found {
		t.Fatalf("AfterMedia fragment/authority writes should mount: found=%v err=%v reservation=%#v authority=%#v", found, err, reservation, authority)
	}
}

func FuzzReadBank(f *testing.F) {
	frame := checkpointGoldens(f)["full-64-owner-frame"]
	layout := bankLayout(f)
	media, reservation, _ := makeBankMedia(f, layout, ftlmetadatacheckpointlayout.BankA, frame)
	slots := append(append([]ftlmetadatacheckpointlayout.Slot(nil), reservation.Fragments...), reservation.Authority)
	for index, slot := range slots {
		f.Add(index, media[slot].Bytes, media[slot].Programmed)
	}
	f.Fuzz(func(t *testing.T, target int, bytes []byte, programmed bool) {
		selected := slots[uint64(target)%uint64(len(slots))]
		candidate, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			if slot == selected {
				return nandpageprogramcuts.PageState{Bytes: bytes, Programmed: programmed}, nil
			}
			return clonePage(media[slot]), nil
		})
		if err != nil || !found {
			if found || !reflect.DeepEqual(candidate, Candidate{}) {
				t.Fatal("incomplete/refused bank returned candidate")
			}
			return
		}
		frame, err := ftlmetadatacheckpointrecord.Encode(candidate.Checkpoint)
		if err != nil || len(frame) != int(candidate.Authority.CheckpointLength) || binary.LittleEndian.Uint32(frame[len(frame)-4:]) != candidate.Authority.CheckpointChecksum {
			t.Fatalf("accepted candidate violates authority binding: %v", err)
		}
	})
}

func makeBankMedia(t testing.TB, layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, frame []byte) (map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, ftlmetadatacheckpointlayout.Reservation, ftlcheckpointbankauthority.Record) {
	t.Helper()
	checkpoint, err := ftlmetadatacheckpointrecord.Decode(frame)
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
	media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState)
	for index, page := range packed {
		outcome, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(), page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
		if err != nil || outcome.Acknowledged || !outcome.State.Programmed {
			t.Fatalf("lost-ack fragment program: %#v %v", outcome, err)
		}
		media[reservation.Fragments[index]] = outcome.State
	}
	sequence := uint64(0)
	if checkpoint.HasLast {
		cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(checkpoint.Last)
		if err != nil {
			t.Fatal(err)
		}
		sequence, _ = cursor.LastSequence()
	}
	authority := ftlcheckpointbankauthority.Record{Bank: uint8(bank), Generation: 9, MixedSequence: sequence, CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:])}
	outcome, err := ftlcheckpointauthoritypage.Program(erasedPage(), authority, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || outcome.Acknowledged || !outcome.State.Programmed {
		t.Fatalf("lost-ack authority program: %#v %v", outcome, err)
	}
	media[reservation.Authority] = outcome.State
	return media, reservation, authority
}

func checkpointGoldens(t testing.TB) map[string][]byte {
	t.Helper()
	data, err := os.ReadFile("../ftl-metadata-checkpoint-record/testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var document goldenDocument
	if err := json.Unmarshal(data, &document); err != nil {
		t.Fatal(err)
	}
	frames := make(map[string][]byte, len(document.Frames))
	for _, vector := range document.Frames {
		frame, err := hex.DecodeString(vector.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		frames[vector.Name] = frame
	}
	return frames
}

func bankLayout(t testing.TB) ftlmetadatacheckpointlayout.Layout {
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
	metadata, err := ftlmetadatalayout.New(128, 1, reserved)
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatacheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		t.Fatal(err)
	}
	return layout
}

func authorityPage(t testing.TB, authority ftlcheckpointbankauthority.Record) nandpageprogramcuts.PageState {
	t.Helper()
	outcome, err := ftlcheckpointauthoritypage.Program(erasedPage(), authority, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	return outcome.State
}

func fragmentPages(t testing.TB, frame []byte) []nandpageprogramcuts.PageState {
	t.Helper()
	packed, err := ftlmetadatacheckpointfragments.Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	pages := make([]nandpageprogramcuts.PageState, len(packed))
	for i, page := range packed {
		outcome, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(), page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		pages[i] = outcome.State
	}
	return pages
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

func clonePage(page nandpageprogramcuts.PageState) nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
}

func recommitFTLC(t testing.TB, frame []byte) {
	t.Helper()
	// Use the public lower codec to ensure the alternate fixture stays valid.
	var record ftlmetadatacheckpointrecord.Record
	if _, err := ftlmetadatacheckpointrecord.Decode(frame); err == nil {
		return
	}
	// The second valid empty fixture differs by its physical geometry byte.
	// The lower encoder provides its canonical checksum for that header.
	record = ftlmetadatacheckpointrecord.Record{LogicalPages: int64(frame[6]), PhysicalPages: int64(frame[7])}
	encoded, err := ftlmetadatacheckpointrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	copy(frame, encoded)
}
