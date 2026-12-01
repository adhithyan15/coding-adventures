package ftlcheckpointbankreader

import (
	"bytes"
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
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestReadVersionedFrameReturnsRawVersionTwoInBothOrientations(t *testing.T) {
	layout := bankLayout(t)
	frame := rawVersionTwoFrame()
	for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		t.Run(bankName(bank), func(t *testing.T) {
			media, reservation, authority := rawVersionTwoMedia(t, layout, bank, frame)
			shared := make([]byte, ftlcheckpointauthoritypage.SlotSize)
			var trace []ftlmetadatacheckpointlayout.Slot
			var declaredPayload []byte
			calls := 0
			got, found, err := ReadVersionedFrame(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				trace = append(trace, slot)
				page := media[slot]
				copy(shared, page.Bytes)
				return nandpageprogramcuts.PageState{Bytes: shared, Programmed: page.Programmed}, nil
			}, func(prefix []byte) (int64, error) {
				calls++
				if !bytes.Equal(prefix, frame[:ftlmetadatacheckpointfragments.PayloadSize]) {
					t.Fatalf("detached declared prefix=%x want=%x", prefix, frame[:ftlmetadatacheckpointfragments.PayloadSize])
				}
				declaredPayload = prefix
				prefix[0] ^= 0xff
				return int64(len(frame)), nil
			})
			if err != nil || !found || calls != 1 || got.Authority != authority || got.PredecessorGeneration != 1 || got.PredecessorLeadErases != 5 || !bytes.Equal(got.Bytes, frame) {
				t.Fatalf("raw version-two read=%#v found=%v err=%v declaration-calls=%d", got, found, err, calls)
			}
			wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
			if !reflect.DeepEqual(trace, wantTrace) {
				t.Fatalf("read order=%v want=%v", trace, wantTrace)
			}
			for index := range shared {
				shared[index] ^= 0xff
			}
			for index := range declaredPayload {
				declaredPayload[index] ^= 0xff
			}
			if !bytes.Equal(got.Bytes, frame) {
				t.Fatal("returned frame shares declaration or page-read buffer")
			}

			// The old direct API still applies the version-one FTLC decoder.
			legacyCalls := 0
			legacy, legacyFound, legacyErr := ReadVersioned(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				legacyCalls++
				return clonePage(media[slot]), nil
			})
			if !reflect.DeepEqual(legacy, VersionedCandidate{}) || legacyFound || legacyErr != ftlmetadatacheckpointrecord.ErrVersion || legacyCalls != 1 {
				t.Fatalf("legacy reader changed raw-version refusal: %#v found=%v err=%v calls=%d", legacy, legacyFound, legacyErr, legacyCalls)
			}
		})
	}
}

func TestReadVersionedFrameBindsSeveralFragmentWidths(t *testing.T) {
	frames := checkpointGoldens(t)
	layout := bankLayout(t)
	for _, name := range []string{"empty", "full-64-owner-frame"} {
		for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
			t.Run(name+"/"+bankName(bank), func(t *testing.T) {
				media, reservation, authority, _, _ := makeVersionedBankMedia(t, layout, bank, frames[name], true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
				var trace []ftlmetadatacheckpointlayout.Slot
				var declared int
				got, found, err := ReadVersionedFrame(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
					trace = append(trace, slot)
					return clonePage(media[slot]), nil
				}, func(prefix []byte) (int64, error) {
					declared++
					return ftlmetadatacheckpointrecord.DeclaredLength(prefix)
				})
				if err != nil || !found || declared != 1 || !bytes.Equal(got.Bytes, frames[name]) || got.Authority != authority || got.PredecessorGeneration != 9 || got.PredecessorLeadErases != 17 {
					t.Fatalf("ReadVersionedFrame=%#v found=%v err=%v declarations=%d", got, found, err, declared)
				}
				wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
				if !reflect.DeepEqual(trace, wantTrace) {
					t.Fatalf("trace=%v want=%v", trace, wantTrace)
				}
			})
		}
	}
}

func TestReadVersionedFrameNilAndMissingPrecedence(t *testing.T) {
	layout := bankLayout(t)
	if got, found, err := ReadVersionedFrame(ftlmetadatacheckpointlayout.Layout{}, ftlmetadatacheckpointlayout.BankA, nil, nil); !reflect.DeepEqual(got, VersionedFrame{}) || found || err != ftlmetadatacheckpointlayout.ErrUnconfigured {
		t.Fatalf("layout precedes both nils: %#v/%v/%v", got, found, err)
	}
	if got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.Bank(2), nil, nil); !reflect.DeepEqual(got, VersionedFrame{}) || found || err != ftlmetadatacheckpointlayout.ErrInvalidBank {
		t.Fatalf("bank precedes both nils: %#v/%v/%v", got, found, err)
	}
	called := 0
	if got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, nil, nil); !reflect.DeepEqual(got, VersionedFrame{}) || found || err != ErrNilReader {
		t.Fatalf("reader precedes nil declaration: %#v/%v/%v", got, found, err)
	}
	if got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		called++
		return erasedPage(), nil
	}, nil); !reflect.DeepEqual(got, VersionedFrame{}) || found || err != ErrNilDeclaredLength || called != 0 {
		t.Fatalf("nil declaration before media: %#v/%v/%v reads=%d", got, found, err, called)
	}

	frame := checkpointGoldens(t)["empty"]
	media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	for _, state := range []nandpageprogramcuts.PageState{erasedPage(), {Bytes: erasedBytes(ftlmetadatacheckpointfragments.SlotSize), Programmed: true}} {
		media[reservation.Fragments[0]] = state
		called = 0
		reads := 0
		got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			reads++
			return clonePage(media[slot]), nil
		}, func([]byte) (int64, error) { called++; return int64(len(frame)), nil })
		if !reflect.DeepEqual(got, VersionedFrame{}) || found || err != nil || called != 0 || reads != 1 {
			t.Fatalf("uncommitted first fragment=%#v/%v/%v callback=%d reads=%d", got, found, err, called, reads)
		}
	}
	media, reservation, _, _, _ = makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	media[reservation.Authority] = erasedPage()
	reads := 0
	got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		reads++
		return clonePage(media[slot]), nil
	}, func([]byte) (int64, error) { called++; return int64(len(frame)), nil })
	if !reflect.DeepEqual(got, VersionedFrame{}) || found || err != nil || reads != 2 {
		t.Fatalf("uncommitted authority=%#v/%v/%v reads=%d", got, found, err, reads)
	}
}

func TestReadVersionedFrameReturnsExactCallbackAndReadErrors(t *testing.T) {
	layout := bankLayout(t)
	frame := checkpointGoldens(t)["full-64-owner-frame"]
	media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	decline := errors.New("declared-length callback failure")
	calls := 0
	got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		return clonePage(media[slot]), nil
	}, func([]byte) (int64, error) { return 0, decline })
	if !reflect.DeepEqual(got, VersionedFrame{}) || found || err != decline || calls != 1 {
		t.Fatalf("declaration refusal=%#v/%v/%v calls=%d", got, found, err, calls)
	}

	readFault := errors.New("raw frame read fault")
	positions := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	for failureAt := range positions {
		calls := 0
		got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			index := calls
			calls++
			if index == failureAt {
				return nandpageprogramcuts.PageState{}, readFault
			}
			return clonePage(media[slot]), nil
		}, func(prefix []byte) (int64, error) { return ftlmetadatacheckpointrecord.DeclaredLength(prefix) })
		if !reflect.DeepEqual(got, VersionedFrame{}) || found || err != readFault || calls != failureAt+1 {
			t.Fatalf("physical failure %d=%#v/%v/%v calls=%d", failureAt, got, found, err, calls)
		}
	}
}

func TestReadVersionedFrameChecksAuthorityBeforeRemainingFragments(t *testing.T) {
	layout := bankLayout(t)
	frame := checkpointGoldens(t)["full-64-owner-frame"]
	for _, test := range []struct {
		name      string
		edit      func(*ftlcheckpointbankauthority.Record)
		want      error
		stopEarly bool
	}{
		{"wrong bank", func(authority *ftlcheckpointbankauthority.Record) { authority.Bank = 1 }, ErrBankMismatch, true},
		{"wrong width", func(authority *ftlcheckpointbankauthority.Record) { authority.CheckpointLength-- }, ErrCheckpointLengthMismatch, true},
		{"wrong trailer", func(authority *ftlcheckpointbankauthority.Record) { authority.CheckpointChecksum++ }, ErrCheckpointChecksumMismatch, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			media, reservation, authority, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			test.edit(&authority)
			slot, err := ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
				Authority: authority, PredecessorGeneration: 9, PredecessorLeadErases: 17,
			})
			if err != nil {
				t.Fatal(err)
			}
			programmed, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if err != nil {
				t.Fatal(err)
			}
			media[reservation.Authority] = programmed.State
			var trace []ftlmetadatacheckpointlayout.Slot
			got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				trace = append(trace, slot)
				return clonePage(media[slot]), nil
			}, func(prefix []byte) (int64, error) { return ftlmetadatacheckpointrecord.DeclaredLength(prefix) })
			if !reflect.DeepEqual(got, VersionedFrame{}) || found || err != test.want {
				t.Fatalf("authority refusal=%#v/%v/%v want %v", got, found, err, test.want)
			}
			wantTrace := []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}
			if !test.stopEarly {
				wantTrace = append(wantTrace, reservation.Fragments[1:]...)
			}
			if !reflect.DeepEqual(trace, wantTrace) {
				t.Fatalf("authority refusal trace=%v want=%v", trace, wantTrace)
			}
		})
	}
}

func TestReadVersionedFrameStopsAfterEarlierFragmentError(t *testing.T) {
	layout := bankLayout(t)
	media, reservation, _, _, _ := makeVersionedBankMedia(t, layout, ftlmetadatacheckpointlayout.BankA, checkpointGoldens(t)["empty"], true, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	first := media[reservation.Fragments[0]]
	first.Bytes[0] ^= 0xff
	media[reservation.Fragments[0]] = first
	var trace []ftlmetadatacheckpointlayout.Slot
	got, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	}, func(prefix []byte) (int64, error) { return ftlmetadatacheckpointrecord.DeclaredLength(prefix) })
	if !reflect.DeepEqual(got, VersionedFrame{}) || found || err != ftlmetadatacheckpointrecord.ErrMagic || !reflect.DeepEqual(trace, []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0]}) {
		t.Fatalf("first refusal consulted later coordinate: %#v/%v/%v trace=%v", got, found, err, trace)
	}
}

func rawVersionTwoFrame() []byte {
	frame := make([]byte, 68)
	copy(frame[:4], "FTLC")
	frame[4], frame[5], frame[6], frame[7], frame[8] = 2, 1, 1, 2, 0
	lead := frame[12:64]
	copy(lead[:4], "FTLR")
	lead[4], lead[5], lead[6], lead[7] = 1, 1, 0, 1
	binary.LittleEndian.PutUint64(lead[8:16], 11)
	binary.LittleEndian.PutUint64(lead[16:24], 2)
	lead[32] = 1
	binary.LittleEndian.PutUint32(lead[48:52], crc32.Checksum(lead[:48], crc32.MakeTable(crc32.Castagnoli)))
	binary.LittleEndian.PutUint32(frame[64:68], crc32.Checksum(frame[:64], crc32.MakeTable(crc32.Castagnoli)))
	return frame
}

func rawVersionTwoMedia(t testing.TB, layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, frame []byte) (map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, ftlmetadatacheckpointlayout.Reservation, ftlcheckpointbankauthority.Record) {
	t.Helper()
	reservation, err := layout.Reserve(bank, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState)
	for index, coordinate := range reservation.Fragments {
		page := erasedBytes(ftlmetadatacheckpointfragments.SlotSize)
		start := index * ftlmetadatacheckpointfragments.PayloadSize
		end := start + ftlmetadatacheckpointfragments.PayloadSize
		if end > len(frame) {
			end = len(frame)
		}
		copy(page, frame[start:end])
		page[ftlmetadatacheckpointfragments.PayloadSize] = 0
		media[coordinate] = nandpageprogramcuts.PageState{Bytes: page, Programmed: true}
	}
	authority := ftlcheckpointbankauthority.Record{
		Bank: uint8(bank), Generation: 2, MixedSequence: 11,
		CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:]),
	}
	frameBytes, err := ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
		Authority: authority, PredecessorGeneration: 1, PredecessorLeadErases: 5,
	})
	if err != nil {
		t.Fatal(err)
	}
	programmed, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), frameBytes[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Authority] = programmed.State
	return media, reservation, authority
}

func FuzzReadVersionedFrame(f *testing.F) {
	layout := bankLayout(f)
	frame := rawVersionTwoFrame()
	media, _, _ := rawVersionTwoMedia(f, layout, ftlmetadatacheckpointlayout.BankA, frame)
	f.Add(byte(0), []byte(frame[:12]), true)
	f.Add(byte(1), []byte(frame[:12]), true)
	f.Add(byte(0), []byte("FTLC\x02\x01\x01\x02"), false)
	slots := make([]ftlmetadatacheckpointlayout.Slot, 0, len(media))
	for slot := range media {
		slots = append(slots, slot)
	}
	// Use the layout's reservation order instead of map iteration for seed stability.
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 0)
	slots = append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	f.Fuzz(func(t *testing.T, target byte, header []byte, committed bool) {
		if len(header) > 64 {
			header = header[:64]
		}
		selected := slots[int(target)%len(slots)]
		trace := 0
		candidate, found, err := ReadVersionedFrame(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			trace++
			if slot == selected {
				page := clonePage(media[slot])
				if slot == reservation.Fragments[0] {
					copy(page.Bytes, header)
					page.Programmed = committed
					if committed {
						page.Bytes[ftlmetadatacheckpointfragments.PayloadSize] = 0
					}
				}
				return page, nil
			}
			return clonePage(media[slot]), nil
		}, func(prefix []byte) (int64, error) {
			if len(prefix) < 12 || string(prefix[:4]) != "FTLC" || prefix[4] != 2 || prefix[5] != 1 {
				return 0, ftlmetadatacheckpointrecord.ErrVersion
			}
			return int64(68), nil
		})
		if err != nil || !found {
			if found || !reflect.DeepEqual(candidate, VersionedFrame{}) {
				t.Fatal("refused raw versioned read returned a frame")
			}
			return
		}
		wantFrame := append([]byte(nil), frame...)
		if selected == reservation.Fragments[0] {
			copy(wantFrame[:ftlmetadatacheckpointfragments.PayloadSize], header)
		}
		if !bytes.Equal(candidate.Bytes, wantFrame) || trace != len(slots) {
			t.Fatalf("accepted raw frame mismatch or trace=%d", trace)
		}
	})
}
