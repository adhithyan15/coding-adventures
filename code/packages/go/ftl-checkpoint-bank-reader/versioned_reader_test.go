package ftlcheckpointbankreader

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlmetadatacheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestReadVersionedBothBanksAndAuthorityVersions(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		for _, name := range []string{"empty", "full-64-owner-frame"} {
			for _, successor := range []bool{false, true} {
				label := "v1"
				if successor {
					label = "v2"
				}
				t.Run(label+"/"+name+"/"+bankName(bank), func(t *testing.T) {
					media, reservation, authority, predecessorGeneration, predecessorErases := makeVersionedBankMedia(t, layout, bank, frames[name], successor, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
					var trace []ftlmetadatacheckpointlayout.Slot
					got, found, err := ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
						trace = append(trace, slot)
						return clonePage(media[slot]), nil
					})
					checkpoint, decodeErr := ftlmetadatacheckpointrecord.Decode(frames[name])
					want := VersionedCandidate{
						Candidate:             Candidate{Authority: authority, Checkpoint: checkpoint},
						PredecessorGeneration: predecessorGeneration,
						PredecessorLeadErases: predecessorErases,
					}
					if decodeErr != nil || err != nil || !found || !reflect.DeepEqual(got, want) {
						t.Fatalf("ReadVersioned = %#v, found=%v, err=%v; want %#v", got, found, err, want)
					}
					wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
					if !reflect.DeepEqual(trace, wantTrace) {
						t.Fatalf("trace = %v, want %v", trace, wantTrace)
					}
					if !successor {
						legacy, legacyFound, legacyErr := Read(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
							return clonePage(media[slot]), nil
						})
						if legacyErr != nil || !legacyFound || !reflect.DeepEqual(legacy, got.Candidate) {
							t.Fatalf("legacy v1 Read = %#v %v %v", legacy, legacyFound, legacyErr)
						}
					} else {
						calls := 0
						legacy, legacyFound, legacyErr := Read(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
							calls++
							return clonePage(media[slot]), nil
						})
						if !reflect.DeepEqual(legacy, Candidate{}) || legacyFound || !errors.Is(legacyErr, ftlcheckpointbankauthority.ErrVersion) || calls != 2 {
							t.Fatalf("legacy Read must refuse v2 at authority: %#v %v %v calls=%d", legacy, legacyFound, legacyErr, calls)
						}
					}
				})
			}
		}
	}
}

func TestVersionedCandidateIncludesPredecessorEvidence(t *testing.T) {
	frame := checkpointGoldens(t)["last-loss"]
	layout := bankLayout(t)
	media, _, authority, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankB, frame, true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	got, found, err := ReadVersioned(layout, ftlmetadatacheckpointlayout.BankB, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	})
	if err != nil || !found || got.Authority != authority || got.PredecessorGeneration != 9 || got.PredecessorLeadErases != 17 {
		t.Fatalf("versioned candidate = %#v, found=%v, err=%v", got, found, err)
	}
}

func TestReadVersionedAuthorityEveryPhysicalPrefix(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		for _, successor := range []bool{false, true} {
			media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, bank, frames["empty"], successor, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			authority := media[reservation.Authority]
			for prefix := 0; prefix < ftlcheckpointauthoritypage.SlotSize; prefix++ {
				partial, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), authority.Bytes, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
				if err != nil {
					t.Fatalf("prefix %d: %v", prefix, err)
				}
				media[reservation.Authority] = partial.State
				got, found, err := ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
					return clonePage(media[slot]), nil
				})
				if !reflect.DeepEqual(got, VersionedCandidate{}) || found || err != nil {
					t.Fatalf("prefix %d successor=%v => %#v %v %v; expected no candidate", prefix, successor, got, found, err)
				}
			}
			media[reservation.Authority] = authority
			got, found, err := ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				return clonePage(media[slot]), nil
			})
			wantGeneration := uint64(9)
			if successor {
				wantGeneration++
			}
			if err != nil || !found || got.Candidate.Authority.Generation != wantGeneration {
				t.Fatalf("complete authority successor=%v => %#v %v %v", successor, got, found, err)
			}
		}
	}
}

func TestReadVersionedEveryFragmentProgramPrefix(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		for _, successor := range []bool{false, true} {
			media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, bank, frames["full-64-owner-frame"], successor, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			packed, err := ftlmetadatacheckpointfragments.Pack(frames["full-64-owner-frame"])
			if err != nil {
				t.Fatal(err)
			}
			for fragmentIndex, fragment := range packed {
				for prefix := 0; prefix < ftlmetadatacheckpointfragments.SlotSize; prefix++ {
					cut, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(), fragment[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
					if err != nil {
						t.Fatalf("fragment %d prefix %d: %v", fragmentIndex, prefix, err)
					}
					media[reservation.Fragments[fragmentIndex]] = cut.State
					calls := 0
					got, found, err := ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
						calls++
						return clonePage(media[slot]), nil
					})
					if !reflect.DeepEqual(got, VersionedCandidate{}) || found {
						t.Fatalf("fragment %d prefix %d successor=%v => %#v %v %v", fragmentIndex, prefix, successor, got, found, err)
					}
					if fragmentIndex == 0 {
						if err != nil || calls != 1 {
							t.Fatalf("leading fragment cut %d: err=%v calls=%d", prefix, err, calls)
						}
					} else if !errors.Is(err, ftlmetadatacheckpointfragments.ErrUncommittedFragment) || calls != len(packed)+1 {
						t.Fatalf("fragment %d prefix %d: err=%v calls=%d", fragmentIndex, prefix, err, calls)
					}
				}
				media[reservation.Fragments[fragmentIndex]] = cutCompleteFragment(t, fragment)
			}
		}
	}
}

func TestReadVersionedEveryReadFaultAndBorrowedBuffer(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	readFailure := errors.New("versioned page read failed")
	for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, bank, frames["full-64-owner-frame"], true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
		positions := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
		for failedAt := range positions {
			calls := 0
			got, found, err := ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				index := calls
				calls++
				if index == failedAt {
					return nandpageprogramcuts.PageState{}, readFailure
				}
				return clonePage(media[slot]), nil
			})
			if !reflect.DeepEqual(got, VersionedCandidate{}) || found || !errors.Is(err, readFailure) || calls != failedAt+1 {
				t.Fatalf("bank %s read fault %d => %#v %v %v calls=%d", bankName(bank), failedAt, got, found, err, calls)
			}
		}

		shared := make([]byte, ftlcheckpointauthoritypage.SlotSize)
		got, found, err := ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			page := media[slot]
			copy(shared, page.Bytes)
			return nandpageprogramcuts.PageState{Bytes: shared, Programmed: page.Programmed}, nil
		})
		if err != nil || !found || got.PredecessorGeneration != 9 || got.PredecessorLeadErases != 17 || !got.Checkpoint.HasLast {
			t.Fatalf("reused-buffer versioned read => %#v %v %v", got, found, err)
		}
		wantStale := append([]bool(nil), got.Checkpoint.Last.EraseIntent.Stale...)
		for slot, page := range media {
			for index := range page.Bytes {
				page.Bytes[index] ^= 0xff
			}
			media[slot] = page
		}
		if !reflect.DeepEqual(got.Checkpoint.Last.EraseIntent.Stale, wantStale) {
			t.Fatal("versioned candidate retained callback-owned buffers")
		}
	}
}

func TestReadVersionedAuthorityRefusalsPreserveFirstError(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frames["empty"], true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	page := media[reservation.Authority]
	page.Bytes[32] = 0 // invalid v2 predecessor generation.
	checksum := crc32.Checksum(page.Bytes[:48], crc32.MakeTable(crc32.Castagnoli))
	binary.LittleEndian.PutUint32(page.Bytes[48:52], checksum)
	media[reservation.Authority] = page
	var trace []ftlmetadatacheckpointlayout.Slot
	if got, found, err := ReadVersioned(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, VersionedCandidate{}) || found || !errors.Is(err, ftlcheckpointbankauthority.ErrPredecessorGeneration) {
		t.Fatalf("invalid v2 predecessor => %#v %v %v", got, found, err)
	}
	if !reflect.DeepEqual(trace, []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}) {
		t.Fatalf("invalid authority continued reads: %v", trace)
	}

	// A valid frame with the wrong mixed watermark must be refused only after
	// all fragments have been read and the checkpoint has passed decoding.
	media, reservation, authority, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frames["last-loss"], true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	authority.MixedSequence++
	successor := ftlcheckpointbankauthority.Successor{Authority: authority, PredecessorGeneration: 9, PredecessorLeadErases: 17}
	slot, err := ftlcheckpointauthoritypage.EncodeSuccessorSlot(successor)
	if err != nil {
		t.Fatal(err)
	}
	committed, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Authority] = committed.State
	trace = nil
	if got, found, err := ReadVersioned(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	}); !reflect.DeepEqual(got, VersionedCandidate{}) || found || !errors.Is(err, ErrMixedSequenceMismatch) {
		t.Fatalf("wrong v2 sequence => %#v %v %v", got, found, err)
	}
	wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	if !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("mixed mismatch trace=%v want=%v", trace, wantTrace)
	}
}

func TestVersionedReaderPropagatesAuthorityDecodeRefusal(t *testing.T) {
	frame := checkpointGoldens(t)["empty"]
	layout := bankLayout(t)
	media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	page := media[reservation.Authority]
	page.Bytes[32] = 0
	binary.LittleEndian.PutUint32(page.Bytes[48:52], crc32.Checksum(page.Bytes[:48], crc32.MakeTable(crc32.Castagnoli)))
	media[reservation.Authority] = page
	got, found, err := ReadVersioned(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	})
	if !reflect.DeepEqual(got, VersionedCandidate{}) || found || !errors.Is(err, ftlcheckpointbankauthority.ErrPredecessorGeneration) {
		t.Fatalf("invalid v2 predecessor: candidate=%#v found=%v err=%v", got, found, err)
	}
}

func FuzzReadVersionedBank(f *testing.F) {
	frames := checkpointGoldens(f)
	layout := bankLayout(f)
	media, reservation, _, _, _ := makeVersionedBankMedia(f, layout, ftlmetadatacheckpointlayout.BankA, frames["full-64-owner-frame"], true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	slots := append(append([]ftlmetadatacheckpointlayout.Slot(nil), reservation.Fragments...), reservation.Authority)
	for index, slot := range slots {
		f.Add(index, media[slot].Bytes, media[slot].Programmed)
	}
	f.Fuzz(func(t *testing.T, target int, bytes []byte, programmed bool) {
		selected := slots[uint64(target)%uint64(len(slots))]
		candidate, found, err := ReadVersioned(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			if slot == selected {
				return nandpageprogramcuts.PageState{Bytes: bytes, Programmed: programmed}, nil
			}
			return clonePage(media[slot]), nil
		})
		if err != nil || !found {
			if found || !reflect.DeepEqual(candidate, VersionedCandidate{}) {
				t.Fatal("incomplete/refused versioned bank returned candidate")
			}
			return
		}
		frame, err := ftlmetadatacheckpointrecord.Encode(candidate.Checkpoint)
		if err != nil || len(frame) != int(candidate.Authority.CheckpointLength) || binary.LittleEndian.Uint32(frame[len(frame)-4:]) != candidate.Authority.CheckpointChecksum {
			t.Fatalf("accepted candidate violates checkpoint authority binding: %v", err)
		}
		if candidate.PredecessorGeneration == 0 && candidate.PredecessorLeadErases != 0 {
			t.Fatal("candidate exposed erase evidence without a predecessor")
		}
		if candidate.PredecessorGeneration != 0 && candidate.Authority.Generation != candidate.PredecessorGeneration+1 {
			t.Fatal("candidate predecessor generation is not adjacent")
		}
	})
}

func makeVersionedBankMedia(t testing.TB, layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, frame []byte, successor bool, authorityCut nandpageprogramcuts.Cut) (map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, ftlmetadatacheckpointlayout.Reservation, ftlcheckpointbankauthority.Record, uint64, uint64) {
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
	media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, len(packed)+1)
	for index, fragment := range packed {
		outcome, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(), fragment[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
		if err != nil {
			t.Fatal(err)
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
	currentGeneration := uint64(9)
	predecessorGeneration := uint64(0)
	predecessorErases := uint64(0)
	if successor {
		currentGeneration = 10
		predecessorGeneration = 9
		predecessorErases = 17
	}
	authority := ftlcheckpointbankauthority.Record{
		Bank:               uint8(bank),
		Generation:         currentGeneration,
		MixedSequence:      sequence,
		CheckpointLength:   uint32(len(frame)),
		CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlmetadatacheckpointrecord.ChecksumSize:]),
	}
	var slot [ftlcheckpointauthoritypage.SlotSize]byte
	if successor {
		slot, err = ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
			Authority: authority, PredecessorGeneration: predecessorGeneration, PredecessorLeadErases: predecessorErases,
		})
	} else {
		slot, err = ftlcheckpointauthoritypage.EncodeSlot(authority)
	}
	if err != nil {
		t.Fatal(err)
	}
	installed, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), slot[:], authorityCut)
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Authority] = installed.State
	return media, reservation, authority, predecessorGeneration, predecessorErases
}

func cutCompleteFragment(t testing.TB, fragment [ftlmetadatacheckpointfragments.SlotSize]byte) nandpageprogramcuts.PageState {
	t.Helper()
	outcome, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(), fragment[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	return outcome.State
}

func bankName(bank ftlmetadatacheckpointlayout.Bank) string {
	if bank == ftlmetadatacheckpointlayout.BankA {
		return "bank-a"
	}
	return "bank-b"
}
