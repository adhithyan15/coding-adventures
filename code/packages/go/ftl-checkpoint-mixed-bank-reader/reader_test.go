package ftlcheckpointmixedbankreader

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
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatacheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatamixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type goldenFrame struct {
	Name     string `json:"name"`
	FrameHex string `json:"frame_hex"`
}
type goldenDocument struct {
	Version int           `json:"version"`
	Frames  []goldenFrame `json:"frames"`
}

type authorityVersion uint8

const (
	authorityV1 authorityVersion = 1
	authorityV2 authorityVersion = 2
)

func TestReadBothAuthorityVersionsAndCheckpointCodecs(t *testing.T) {
	layout := bankLayout(t)
	frames := goldenFrames(t)
	frames = append(frames, goldenFrame{Name: "legacy-lowest-nonzero", FrameHex: hex.EncodeToString(legacySequenceOneFrame(t))})
	for _, fixture := range frames {
		frame, err := hex.DecodeString(fixture.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		for _, authVersion := range []authorityVersion{authorityV1, authorityV2} {
			for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
				for _, cut := range []struct {
					name string
					cut  nandpageprogramcuts.Cut
					ack  bool
				}{{"acknowledged", nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}, true}, {"durable-lost-response", nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}, false}} {
					t.Run(fixture.Name+"/authority-v"+string(rune('0'+authVersion))+"/"+bankName(bank)+"/"+cut.name, func(t *testing.T) {
						media, reservation, authority, predecessor, eraseCount, ack := makeMedia(t, layout, bank, frame, authVersion, cut.cut)
						if ack != cut.ack {
							t.Fatalf("fixture acknowledgement=%t want=%t", ack, cut.ack)
						}
						wantCheckpoint, err := ftlmetadatamixedcheckpoint.Decode(frame)
						if err != nil {
							t.Fatal(err)
						}
						var trace []ftlmetadatacheckpointlayout.Slot
						got, found, err := Read(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
							trace = append(trace, slot)
							page, ok := media[slot]
							if !ok {
								return nandpageprogramcuts.PageState{}, errors.New("reader touched unselected bank or uninitialized page")
							}
							return clonePage(page), nil
						})
						if err != nil || !found {
							t.Fatalf("Read=%#v found=%v err=%v", got, found, err)
						}
						want := Candidate{Authority: authority, PredecessorGeneration: predecessor, PredecessorLeadErases: eraseCount, Checkpoint: wantCheckpoint}
						if !reflect.DeepEqual(got, want) {
							t.Fatalf("candidate=%#v want=%#v", got, want)
						}
						if authVersion == authorityV1 && (got.PredecessorGeneration != 0 || got.PredecessorLeadErases != 0) {
							t.Fatal("legacy authority exposed predecessor evidence")
						}
						wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
						if !reflect.DeepEqual(trace, wantTrace) {
							t.Fatalf("read trace=%v want=%v", trace, wantTrace)
						}
					})
				}
			}
		}
	}
}

func TestReadRetainsDetachedCheckpointWhenPageReaderReusesStorage(t *testing.T) {
	layout := bankLayout(t)
	frame, _ := hex.DecodeString(goldenFrameByName(t, "lead-maximum-64-owner-frame").FrameHex)
	media, reservation, authority, predecessor, eraseCount, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankB, frame, authorityV2, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	shared := make([]byte, ftlcheckpointauthoritypage.SlotSize)
	var trace []ftlmetadatacheckpointlayout.Slot
	got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankB, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		copy(shared, media[slot].Bytes)
		return nandpageprogramcuts.PageState{Bytes: shared, Programmed: media[slot].Programmed}, nil
	})
	if err != nil || !found {
		t.Fatalf("Read=%#v found=%v err=%v", got, found, err)
	}
	wantCheckpoint, err := ftlmetadatamixedcheckpoint.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	want := Candidate{Authority: authority, PredecessorGeneration: predecessor, PredecessorLeadErases: eraseCount, Checkpoint: wantCheckpoint}
	for index := range shared {
		shared[index] ^= 0xff
	}
	for _, page := range media {
		for index := range page.Bytes {
			page.Bytes[index] = 0
		}
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatal("candidate shares reader buffers or physical media")
	}
	wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	if !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("reader trace=%v want=%v", trace, wantTrace)
	}
}

func TestReadReturnsNoCandidateForMissingOrUncommittedPages(t *testing.T) {
	layout := bankLayout(t)
	frame, _ := hex.DecodeString(goldenFrameByName(t, "legacy-empty").FrameHex)
	for _, point := range []string{"first-fragment", "authority"} {
		media, reservation, _, _, _, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, authorityV1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if point == "first-fragment" {
			media[reservation.Fragments[0]] = erasedPage(ftlmetadatacheckpointfragments.SlotSize)
		} else {
			media[reservation.Authority] = erasedPage(ftlcheckpointauthoritypage.SlotSize)
		}
		var trace []ftlmetadatacheckpointlayout.Slot
		got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			trace = append(trace, slot)
			return clonePage(media[slot]), nil
		})
		if !reflect.DeepEqual(got, Candidate{}) || found || err != nil {
			t.Fatalf("%s=%#v found=%v err=%v", point, got, found, err)
		}
		wantTrace := []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0]}
		if point == "authority" {
			wantTrace = append(wantTrace, reservation.Authority)
		}
		if !reflect.DeepEqual(trace, wantTrace) {
			t.Fatalf("%s trace=%v want=%v", point, trace, wantTrace)
		}
	}
}

func TestReadUsesLeadCodecForVersionTwo(t *testing.T) {
	layout := bankLayout(t)
	frame, _ := hex.DecodeString(goldenFrameByName(t, "lead-empty-owners-bank-a").FrameHex)
	media, _, authority, _, _, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, authorityV1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	})
	wantCheckpoint, decodeErr := ftlmetadatamixedcheckpoint.Decode(frame)
	if decodeErr != nil {
		t.Fatal(decodeErr)
	}
	want := Candidate{Authority: authority, Checkpoint: wantCheckpoint}
	if err != nil || !found || !reflect.DeepEqual(got, want) {
		t.Fatalf("version-two candidate=%#v/%v/%v want=%#v", got, found, err, want)
	}
}

func TestReadRejectsWrongMixedSequence(t *testing.T) {
	layout := bankLayout(t)
	frame, _ := hex.DecodeString(goldenFrameByName(t, "legacy-empty").FrameHex)
	media, reservation, _, _, _, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, authorityV1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	authority := ftlcheckpointbankauthority.Record{
		Bank: 0, Generation: 9, MixedSequence: 1, CheckpointLength: uint32(len(frame)),
		CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlmetadatacheckpointrecord.ChecksumSize:]),
	}
	slot, err := ftlcheckpointauthoritypage.EncodeSlot(authority)
	if err != nil {
		t.Fatal(err)
	}
	programmed, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(ftlcheckpointauthoritypage.SlotSize), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Authority] = programmed.State
	got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return clonePage(media[slot]), nil
	})
	if !reflect.DeepEqual(got, Candidate{}) || found || err != ftlcheckpointbankreader.ErrMixedSequenceMismatch {
		t.Fatalf("mixed sequence mismatch=%#v/%v/%v", got, found, err)
	}
}

func TestReadReportsActualUncommittedProgramPrefixes(t *testing.T) {
	layout := bankLayout(t)
	frame, _ := hex.DecodeString(goldenFrameByName(t, "legacy-full-64-owner-frame").FrameHex)
	for _, authVersion := range []authorityVersion{authorityV1, authorityV2} {
		media, reservation, _, _, _, ack := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankB, frame, authVersion, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: ftlcheckpointauthoritypage.SlotSize - 1})
		if ack {
			t.Fatal("partial authority program was acknowledged")
		}
		var trace []ftlmetadatacheckpointlayout.Slot
		got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankB, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			trace = append(trace, slot)
			return clonePage(media[slot]), nil
		})
		wantTrace := []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}
		if !reflect.DeepEqual(got, Candidate{}) || found || err != nil || !reflect.DeepEqual(trace, wantTrace) {
			t.Fatalf("partial v%d authority=%#v/%v/%v trace=%v", authVersion, got, found, err, trace)
		}
	}

	media, reservation, _, _, _, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, authorityV2, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	payload := erasedBytes(ftlmetadatacheckpointfragments.SlotSize)
	start, end := 0, ftlmetadatacheckpointfragments.PayloadSize
	copy(payload, frame[start:end])
	payload[ftlmetadatacheckpointfragments.PayloadSize] = 0
	partial, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(ftlmetadatacheckpointfragments.SlotSize), payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Fragments[0]] = partial.State
	var trace []ftlmetadatacheckpointlayout.Slot
	got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	})
	if !reflect.DeepEqual(got, Candidate{}) || found || err != nil || !reflect.DeepEqual(trace, []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0]}) {
		t.Fatalf("zero-prefix fragment=%#v/%v/%v trace=%v", got, found, err, trace)
	}
}

func TestReadPropagatesExactRefusalsAndRankMismatch(t *testing.T) {
	layout := bankLayout(t)
	frame, _ := hex.DecodeString(goldenFrameByName(t, "legacy-empty").FrameHex)
	for _, authorityVersion := range []authorityVersion{authorityV1, authorityV2} {
		media, reservation, _, _, _, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, authorityVersion, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		// A valid authority sequence that differs from the decoded empty checkpoint rank.
		authority := ftlcheckpointbankauthority.Record{Bank: 0, Generation: 9, MixedSequence: 1, CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:])}
		var slot [ftlcheckpointauthoritypage.SlotSize]byte
		var err error
		if authorityVersion == authorityV1 {
			slot, err = ftlcheckpointauthoritypage.EncodeSlot(authority)
		} else {
			slot, err = ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{Authority: authority, PredecessorGeneration: 8, PredecessorLeadErases: 4})
		}
		if err != nil {
			t.Fatal(err)
		}
		programmed, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(ftlcheckpointauthoritypage.SlotSize), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		media[reservation.Authority] = programmed.State
		var trace []ftlmetadatacheckpointlayout.Slot
		got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			trace = append(trace, slot)
			return clonePage(media[slot]), nil
		})
		wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
		if !reflect.DeepEqual(got, Candidate{}) || found || err != ftlcheckpointbankreader.ErrMixedSequenceMismatch || !reflect.DeepEqual(trace, wantTrace) {
			t.Fatalf("sequence mismatch=%#v/%v/%v trace=%v", got, found, err, trace)
		}
	}

	// The raw versioned reader checks authority-bound stored trailer bytes, then
	// the selected lead codec reports its own computed-checksum error.
	leadFrame, _ := hex.DecodeString(goldenFrameByName(t, "lead-empty-owners-bank-a").FrameHex)
	media, reservation, _, _, _, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankB, leadFrame, authorityV2, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	first := clonePage(media[reservation.Fragments[0]])
	first.Bytes[12] ^= 1
	media[reservation.Fragments[0]] = first
	var trace []ftlmetadatacheckpointlayout.Slot
	got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankB, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	})
	wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	if !reflect.DeepEqual(got, Candidate{}) || found || err != ftlmetadatacheckpointrecord.ErrChecksum || !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("bad lead codec checksum=%#v/%v/%v trace=%v", got, found, err, trace)
	}

	// Unknown version bytes are routed to the legacy codec; refusal occurs in
	// its header declaration before authority or subsequent fragment reads.
	media, reservation, _, _, _, _ = makeMedia(t, layout, ftlmetadatacheckpointlayout.BankA, leadFrame, authorityV2, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	first = clonePage(media[reservation.Fragments[0]])
	first.Bytes[4] = 3
	media[reservation.Fragments[0]] = first
	trace = nil
	got, found, err = Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	})
	if !reflect.DeepEqual(got, Candidate{}) || found || err != ftlmetadatacheckpointrecord.ErrVersion || !reflect.DeepEqual(trace, []ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0]}) {
		t.Fatalf("unknown version=%#v/%v/%v trace=%v", got, found, err, trace)
	}
}

func TestReadStopsAtFirstPhysicalOrCallbackFailure(t *testing.T) {
	layout := bankLayout(t)
	frame, _ := hex.DecodeString(goldenFrameByName(t, "legacy-full-64-owner-frame").FrameHex)
	media, reservation, _, _, _, _ := makeMedia(t, layout, ftlmetadatacheckpointlayout.BankA, frame, authorityV2, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	positions := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	readFault := errors.New("fixture page read refusal")
	for failureAt := range positions {
		calls := 0
		got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			index := calls
			calls++
			if index == failureAt {
				return nandpageprogramcuts.PageState{}, readFault
			}
			return clonePage(media[slot]), nil
		})
		if !reflect.DeepEqual(got, Candidate{}) || found || err != readFault || calls != failureAt+1 {
			t.Fatalf("read failure at %d=%#v/%v/%v calls=%d", failureAt, got, found, err, calls)
		}
	}

	bad := clonePage(media[reservation.Fragments[1]])
	bad.Bytes = bad.Bytes[:len(bad.Bytes)-1]
	media[reservation.Fragments[1]] = bad
	var trace []ftlmetadatacheckpointlayout.Slot
	got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return clonePage(media[slot]), nil
	})
	wantTrace := append([]ftlmetadatacheckpointlayout.Slot{reservation.Fragments[0], reservation.Authority}, reservation.Fragments[1:]...)
	if !reflect.DeepEqual(got, Candidate{}) || found || err != ftlmetadatacheckpointfragments.ErrPageWidth || !reflect.DeepEqual(trace, wantTrace) {
		t.Fatalf("physical width failure=%#v/%v/%v trace=%v", got, found, err, trace)
	}
}

func TestReadLayoutBankAndNilReaderPrecedence(t *testing.T) {
	layout := bankLayout(t)
	if got, found, err := Read(ftlmetadatacheckpointlayout.Layout{}, ftlmetadatacheckpointlayout.BankA, nil); !reflect.DeepEqual(got, Candidate{}) || found || err != ftlmetadatacheckpointlayout.ErrUnconfigured {
		t.Fatalf("layout precedence=%#v/%v/%v", got, found, err)
	}
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.Bank(2), nil); !reflect.DeepEqual(got, Candidate{}) || found || err != ftlmetadatacheckpointlayout.ErrInvalidBank {
		t.Fatalf("bank precedence=%#v/%v/%v", got, found, err)
	}
	if got, found, err := Read(layout, ftlmetadatacheckpointlayout.BankA, nil); !reflect.DeepEqual(got, Candidate{}) || found || err != ftlcheckpointbankreader.ErrNilReader {
		t.Fatalf("nil reader=%#v/%v/%v", got, found, err)
	}
}

func FuzzRead(f *testing.F) {
	for input := byte(0); input < 16; input++ {
		f.Add(input)
	}
	frames := []struct {
		version byte
		frame   []byte
	}{
		{1, mustFixtureFrame(f, "legacy-empty")},
		{2, mustFixtureFrame(f, "lead-empty-owners-bank-a")},
	}
	layout := bankLayout(f)
	f.Fuzz(func(t *testing.T, input byte) {
		fixture := frames[int(input&1)]
		bank := ftlmetadatacheckpointlayout.Bank((input >> 1) & 1)
		authVersion := authorityV1
		if input&4 != 0 {
			authVersion = authorityV2
		}
		media, _, authority, predecessor, eraseCount, _ := makeMedia(t, layout, bank, fixture.frame, authVersion, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
		if input&8 != 0 {
			reservation, err := layout.Reserve(bank, int64(len(fixture.frame)), 0)
			if err != nil {
				t.Fatal(err)
			}
			badAuthority := ftlcheckpointbankauthority.Record{
				Bank: uint8(bank), Generation: 9, MixedSequence: 1,
				CheckpointLength:   uint32(len(fixture.frame)),
				CheckpointChecksum: binary.LittleEndian.Uint32(fixture.frame[len(fixture.frame)-ftlmetadatacheckpointrecord.ChecksumSize:]),
			}
			if authVersion == authorityV2 {
				badAuthority.Generation = 10
			}
			authority = badAuthority
			var slot [ftlcheckpointauthoritypage.SlotSize]byte
			if authVersion == authorityV2 {
				slot, err = ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{Authority: badAuthority, PredecessorGeneration: 9, PredecessorLeadErases: 17})
			} else {
				slot, err = ftlcheckpointauthoritypage.EncodeSlot(badAuthority)
			}
			if err != nil {
				t.Fatal(err)
			}
			page, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(ftlcheckpointauthoritypage.SlotSize), slot[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if err != nil {
				t.Fatal(err)
			}
			media[reservation.Authority] = page.State
		}
		decoded, decodeErr := ftlmetadatamixedcheckpoint.Decode(fixture.frame)
		var trace []ftlmetadatacheckpointlayout.Slot
		got, found, err := Read(layout, bank, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			trace = append(trace, slot)
			return clonePage(media[slot]), nil
		})
		if decodeErr != nil {
			t.Fatal(decodeErr)
		}
		if input&8 != 0 {
			if !reflect.DeepEqual(got, Candidate{}) || found || err != ftlcheckpointbankreader.ErrMixedSequenceMismatch {
				t.Fatalf("mode=%02x mismatch=%#v/%v/%v", input, got, found, err)
			}
			return
		}
		want := Candidate{Authority: authority, PredecessorGeneration: predecessor, PredecessorLeadErases: eraseCount, Checkpoint: decoded}
		if err != nil || !found || !reflect.DeepEqual(got, want) {
			t.Fatalf("mode=%02x candidate=%#v/%v/%v want=%#v", input, got, found, err, want)
		}
	})
}

func mustFixtureFrame(t testing.TB, name string) []byte {
	t.Helper()
	frame, err := hex.DecodeString(goldenFrameByName(t, name).FrameHex)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func goldenFrames(t testing.TB) []goldenFrame {
	t.Helper()
	data, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var document goldenDocument
	if err := json.Unmarshal(data, &document); err != nil {
		t.Fatal(err)
	}
	if document.Version != 1 || len(document.Frames) < 4 {
		t.Fatalf("invalid portable fixtures: %#v", document)
	}
	return document.Frames
}

func goldenFrameByName(t testing.TB, name string) goldenFrame {
	t.Helper()
	for _, fixture := range goldenFrames(t) {
		if fixture.Name == name {
			return fixture
		}
	}
	t.Fatalf("missing fixture %q", name)
	return goldenFrame{}
}

func bankLayout(t testing.TB) ftlmetadatacheckpointlayout.Layout {
	t.Helper()
	reserved := make([]int64, 127)
	bankA := make([]int64, 63)
	bankB := make([]int64, 64)
	for index := range reserved {
		reserved[index] = int64(index)
	}
	for index := range bankA {
		bankA[index] = int64(index * 2)
	}
	for index := range bankB {
		bankB[index] = int64(index*2 + 1)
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

func bankName(bank ftlmetadatacheckpointlayout.Bank) string {
	if bank == ftlmetadatacheckpointlayout.BankA {
		return "bank-a"
	}
	return "bank-b"
}

func makeMedia(
	t testing.TB,
	layout ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	frame []byte,
	authorityVersion authorityVersion,
	authorityCut nandpageprogramcuts.Cut,
) (map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, ftlmetadatacheckpointlayout.Reservation, ftlcheckpointbankauthority.Record, uint64, uint64, bool) {
	t.Helper()
	checkpoint, err := ftlmetadatamixedcheckpoint.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := layout.Reserve(bank, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	media := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, len(reservation.Fragments)+1)
	for index, coordinate := range reservation.Fragments {
		page := erasedBytes(ftlmetadatacheckpointfragments.SlotSize)
		start := index * ftlmetadatacheckpointfragments.PayloadSize
		end := start + ftlmetadatacheckpointfragments.PayloadSize
		if end > len(frame) {
			end = len(frame)
		}
		copy(page[:], frame[start:end])
		page[ftlmetadatacheckpointfragments.PayloadSize] = 0
		programmed, err := nandpageprogramcuts.Apply(ftlmetadatacheckpointfragments.SlotSize, erasedPage(ftlmetadatacheckpointfragments.SlotSize), page, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		media[coordinate] = programmed.State
	}
	authority := ftlcheckpointbankauthority.Record{
		Bank: uint8(bank), Generation: 9, MixedSequence: checkpoint.MixedSequence,
		CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlmetadatacheckpointrecord.ChecksumSize:]),
	}
	var authoritySlot [ftlcheckpointauthoritypage.SlotSize]byte
	var predecessor, eraseCount uint64
	switch authorityVersion {
	case authorityV1:
		authoritySlot, err = ftlcheckpointauthoritypage.EncodeSlot(authority)
	case authorityV2:
		authority.Generation = 10
		predecessor, eraseCount = 9, 17
		authoritySlot, err = ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
			Authority: authority, PredecessorGeneration: predecessor, PredecessorLeadErases: eraseCount,
		})
	default:
		t.Fatalf("unknown authority version %d", authorityVersion)
	}
	if err != nil {
		t.Fatal(err)
	}
	programmed, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(ftlcheckpointauthoritypage.SlotSize), authoritySlot[:], authorityCut)
	if err != nil {
		t.Fatal(err)
	}
	media[reservation.Authority] = programmed.State
	return media, reservation, authority, predecessor, eraseCount, programmed.Acknowledged
}

func legacySequenceOneFrame(t testing.TB) []byte {
	t.Helper()
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 1}
	observation := ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: mapping,
	}
	frame, err := ftlmetadatacheckpointrecord.Encode(ftlmetadatacheckpointrecord.Record{
		LogicalPages: 1, PhysicalPages: 2, Last: observation, HasLast: true,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 1, PublicationSequence: 1}},
	})
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func erasedPage(size int) nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: erasedBytes(size)}
}
func erasedBytes(size int) []byte {
	result := make([]byte, size)
	for index := range result {
		result[index] = 0xff
	}
	return result
}
func clonePage(page nandpageprogramcuts.PageState) nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
}
