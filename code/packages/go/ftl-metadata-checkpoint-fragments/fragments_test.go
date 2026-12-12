package ftlmetadatacheckpointfragments

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"reflect"
	"strconv"
	"testing"

	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type checkpointGolden struct {
	Name     string `json:"name"`
	FrameHex string `json:"frame_hex"`
}
type checkpointGoldenDocument struct {
	Frames []checkpointGolden `json:"frames"`
}

func TestPackGoldenFragmentsAndUnpack(t *testing.T) {
	goldens := readCheckpointGoldens(t)
	for _, name := range []string{"empty", "one-owner-max-sequence", "last-loss", "obsolete-intent", "full-64-owner-frame"} {
		golden := goldenByName(t, goldens, name)
		frame, err := hex.DecodeString(golden.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := ftlmetadatacheckpointrecord.Decode(frame); err != nil {
			t.Fatalf("fixture %s invalid B5: %v", name, err)
		}
		pages, err := Pack(frame)
		if err != nil {
			t.Fatalf("Pack %s: %v", name, err)
		}
		wantCount := (len(frame) + PayloadSize - 1) / PayloadSize
		if len(pages) != wantCount {
			t.Fatalf("%s fragment count %d, want %d", name, len(pages), wantCount)
		}
		for i, page := range pages {
			want := [SlotSize]byte{}
			for j := 0; j < PayloadSize; j++ {
				want[j] = 0xff
			}
			start, end := i*PayloadSize, (i+1)*PayloadSize
			if end > len(frame) {
				end = len(frame)
			}
			copy(want[:end-start], frame[start:end])
			want[PayloadSize] = 0
			if page != want {
				t.Fatalf("%s fragment %d differs: got %x want %x", name, i, page, want)
			}
		}
		physical := committedPages(pages)
		got, err := Unpack(int64(len(frame)), physical)
		if err != nil || !reflect.DeepEqual(got, frame) {
			t.Fatalf("Unpack %s = %x, %v", name, got, err)
		}
		physical[0].Bytes[0] ^= 0xff
		if !reflect.DeepEqual(got, frame) {
			t.Fatalf("Unpack %s result aliases physical pages", name)
		}
		frame[0] ^= 1
		if pages[0][0] == frame[0] {
			t.Fatalf("Pack %s pages alias frame input", name)
		}
	}
}

func TestPackFrameEveryWidthAndIndependentSlices(t *testing.T) {
	minimum := ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize
	for width := minimum; width <= ftlmetadatacheckpointrecord.MaxFrameSize; width++ {
		frame := make([]byte, width)
		for i := range frame {
			frame[i] = byte(i*29 + width)
		}
		got, err := PackFrame(frame)
		if err != nil {
			t.Fatalf("PackFrame width %d: %v", width, err)
		}
		want := independentPack(width, frame)
		if !reflect.DeepEqual(got, want) {
			t.Fatalf("PackFrame width %d differs from independent slicing", width)
		}
		for index := range got {
			got[index][0] ^= 0xff
		}
		for i := range frame {
			if frame[i] != byte(i*29+width) {
				t.Fatalf("PackFrame width %d retained or changed input", width)
			}
		}
	}
}

func TestPackFrameRefusesOnlyOutOfRangeWidthsAndMalformedBytes(t *testing.T) {
	minimum := ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize
	for _, width := range []int{0, minimum - 1, ftlmetadatacheckpointrecord.MaxFrameSize + 1} {
		got, err := PackFrame(make([]byte, width))
		if got != nil || err != ErrFrameWidth {
			t.Fatalf("PackFrame width %d = %d pages, %v", width, len(got), err)
		}
	}
	if got, err := Pack(make([]byte, minimum-1)); got != nil || err != ftlmetadatacheckpointrecord.ErrLength {
		t.Fatalf("legacy Pack short-width precedence = %v, %v", got, err)
	}
	malformed := make([]byte, minimum)
	for i := range malformed {
		malformed[i] = byte(255 - i)
	}
	pages, err := PackFrame(malformed)
	if err != nil || len(pages) != 1 {
		t.Fatalf("PackFrame malformed bounded bytes = %d pages, %v", len(pages), err)
	}
	got, err := UnpackFrame(int64(len(malformed)), committedPages(pages))
	if err != nil || !bytes.Equal(got, malformed) {
		t.Fatalf("physical round trip of malformed frame = %x, %v", got, err)
	}
	if packed, err := Pack(malformed); packed != nil || err == nil {
		t.Fatalf("legacy Pack accepted malformed bytes: %x, %v", packed, err)
	}
}

func TestPackFrameEmitsCommitMarkerAndErasedTail(t *testing.T) {
	frame := make([]byte, ftlmetadatacheckpointrecord.HeaderSize+ftlmetadatacheckpointrecord.ChecksumSize+3)
	for i := range frame {
		frame[i] = byte(i*17 + 3)
	}
	pages, err := PackFrame(frame)
	if err != nil || len(pages) != 1 {
		t.Fatalf("PackFrame = %d pages, %v", len(pages), err)
	}
	if pages[0][PayloadSize] != 0 {
		t.Fatalf("commit marker = %02x, want 00", pages[0][PayloadSize])
	}
	for _, value := range pages[0][len(frame):PayloadSize] {
		if value != 0xff {
			t.Fatalf("erased padding byte = %02x, want ff", value)
		}
	}
}

func TestPackFrameCanonicalV2VectorAndNANDCuts(t *testing.T) {
	frame, err := hex.DecodeString("46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9")
	if err != nil {
		t.Fatal(err)
	}
	pages, err := PackFrame(frame)
	if err != nil {
		t.Fatal(err)
	}
	if want := independentPack(len(frame), frame); !reflect.DeepEqual(pages, want) {
		t.Fatal("canonical FTLC v2 physical pages differ from independent framing")
	}
	if _, err := ftlmetadatacheckpointrecord.Decode(frame); err != ftlmetadatacheckpointrecord.ErrVersion {
		t.Fatalf("legacy Pack decoder classification = %v", err)
	}
	if legacy, err := Pack(frame); legacy != nil || err != ftlmetadatacheckpointrecord.ErrVersion {
		t.Fatalf("Pack(v2) = %v, %v; want nil, ErrVersion", legacy, err)
	}
	for pageIndex, page := range pages {
		before, err := nandpageprogramcuts.Apply(SlotSize, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}, page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept})
		if err != nil || before.State.Programmed {
			t.Fatalf("before-accept page %d = %+v, %v", pageIndex, before, err)
		}
		prefixState, err := nandpageprogramcuts.Apply(SlotSize, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}, page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: PayloadSize})
		if err != nil || prefixState.State.Bytes[PayloadSize] != 0xff {
			t.Fatalf("consumed-zero page %d = %+v, %v", pageIndex, prefixState, err)
		}
		physical := committedPages(pages)
		physical[pageIndex] = prefixState.State
		if got, err := UnpackFrame(int64(len(frame)), physical); got != nil || err != ErrUncommittedFragment {
			t.Fatalf("prefix before marker page %d = %x, %v", pageIndex, got, err)
		}
		for prefix := 0; prefix < SlotSize; prefix++ {
			outcome, err := nandpageprogramcuts.Apply(SlotSize, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}, page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
			if err != nil {
				t.Fatalf("page %d prefix %d: %v", pageIndex, prefix, err)
			}
			physical := committedPages(pages)
			physical[pageIndex] = outcome.State
			got, unpackErr := UnpackFrame(int64(len(frame)), physical)
			if got != nil || unpackErr != ErrUncommittedFragment {
				t.Fatalf("page %d prefix %d = %x, %v", pageIndex, prefix, got, unpackErr)
			}
		}
		lostAck, err := nandpageprogramcuts.Apply(SlotSize, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}, page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
		if err != nil || lostAck.Acknowledged {
			t.Fatalf("lost acknowledgement page %d = %+v, %v", pageIndex, lostAck, err)
		}
		physical = committedPages(pages)
		physical[pageIndex] = lostAck.State
		if got, err := UnpackFrame(int64(len(frame)), physical); err != nil || !bytes.Equal(got, frame) {
			t.Fatalf("lost acknowledgement recovery page %d = %x, %v", pageIndex, got, err)
		}
	}
	for pageIndex, page := range pages {
		outcome, err := nandpageprogramcuts.Apply(SlotSize, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}, page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil || !outcome.Acknowledged {
			t.Fatalf("complete page %d = %+v, %v", pageIndex, outcome, err)
		}
		physical := committedPages(pages)
		physical[pageIndex] = outcome.State
		got, err := UnpackFrame(int64(len(frame)), physical)
		if err != nil || !bytes.Equal(got, frame) {
			t.Fatalf("complete physical frame = %x, %v", got, err)
		}
	}
}

func TestPackFrameOnePagePhysicalCut(t *testing.T) {
	frame := make([]byte, ftlmetadatacheckpointrecord.HeaderSize+ftlmetadatacheckpointrecord.ChecksumSize)
	for i := range frame {
		frame[i] = byte(i*11 + 9)
	}
	pages, err := PackFrame(frame)
	if err != nil || len(pages) != 1 {
		t.Fatalf("one-page PackFrame=%d,%v", len(pages), err)
	}
	for _, cut := range []nandpageprogramcuts.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	} {
		outcome, err := nandpageprogramcuts.Apply(SlotSize, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}, pages[0][:], cut)
		if err != nil {
			t.Fatalf("cut %#v: %v", cut, err)
		}
		got, unpackErr := UnpackFrame(int64(len(frame)), []nandpageprogramcuts.PageState{outcome.State})
		if cut.Kind == nandpageprogramcuts.BeforeAccept {
			if got != nil || unpackErr != ErrUncommittedFragment {
				t.Fatalf("before-accept = %x, %v", got, unpackErr)
			}
		} else if unpackErr != nil || !bytes.Equal(got, frame) {
			t.Fatalf("durable cut %#v = %x, %v", cut, got, unpackErr)
		}
	}
}

func TestEveryNANDProgramCutOnEachFragment(t *testing.T) {
	goldens := readCheckpointGoldens(t)
	frame, _ := hex.DecodeString(goldenByName(t, goldens, "full-64-owner-frame").FrameHex)
	pages, err := Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	for pageIndex, payload := range pages {
		before := nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}
		cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}, {Kind: nandpageprogramcuts.AfterMedia}, {Kind: nandpageprogramcuts.Complete}}
		for prefix := 0; prefix < SlotSize; prefix++ {
			cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		}
		for _, cut := range cuts {
			outcome, e := nandpageprogramcuts.Apply(SlotSize, before, payload[:], cut)
			if e != nil {
				t.Fatalf("page %d cut %#v: %v", pageIndex, cut, e)
			}
			if outcome.Acknowledged != (cut.Kind == nandpageprogramcuts.Complete) {
				t.Fatalf("page %d cut %#v acknowledgement = %v", pageIndex, cut, outcome.Acknowledged)
			}
			candidate := committedPages(pages)
			candidate[pageIndex] = outcome.State
			got, unpackErr := Unpack(int64(len(frame)), candidate)
			frameBytes, physicalErr := UnpackFrame(int64(len(frame)), candidate)
			if cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete {
				if unpackErr != nil || !reflect.DeepEqual(got, frame) || physicalErr != nil || !reflect.DeepEqual(frameBytes, frame) {
					t.Fatalf("page %d durable cut %#v: codec=%v physical=%v", pageIndex, cut, unpackErr, physicalErr)
				}
			} else if !errors.Is(unpackErr, ErrUncommittedFragment) || got != nil || physicalErr != ErrUncommittedFragment || frameBytes != nil {
				t.Fatalf("page %d torn cut %#v = %x/%v physical=%x/%v", pageIndex, cut, got, unpackErr, frameBytes, physicalErr)
			}
		}
	}
}

func TestUnpackErrorPrecedenceAndFrameValidation(t *testing.T) {
	goldens := readCheckpointGoldens(t)
	frame, _ := hex.DecodeString(goldenByName(t, goldens, "full-64-owner-frame").FrameHex)
	pages, err := Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	committed := committedPages(pages)
	cases := []struct {
		name  string
		width int64
		pages []nandpageprogramcuts.PageState
		want  error
	}{
		{"width before page count", 0, nil, ErrFrameWidth},
		{"page count", int64(len(frame)), committed[:len(committed)-1], ErrPageCount},
		{"extra page", int64(len(frame)), append(append([]nandpageprogramcuts.PageState(nil), committed...), committed[0]), ErrPageCount},
		{"page width", int64(len(frame)), append([]nandpageprogramcuts.PageState{{Bytes: make([]byte, SlotSize-1), Programmed: true}}, committed[1:]...), ErrPageWidth},
		{"uncommitted first page", int64(len(frame)), replacePage(committed, 0, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}), ErrUncommittedFragment},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, e := Unpack(tc.width, tc.pages)
			if !errors.Is(e, tc.want) || got != nil {
				t.Fatalf("Unpack=%x,%v want %v", got, e, tc.want)
			}
		})
	}
	badPadding := replacePage(committed, len(committed)-1, committed[len(committed)-1])
	used := len(frame) - (len(committed)-1)*PayloadSize
	badPadding[len(badPadding)-1].Bytes[used] = 0
	if got, e := Unpack(int64(len(frame)), badPadding); !errors.Is(e, ErrPadding) || got != nil {
		t.Fatalf("padding=%x %v", got, e)
	}
	badMarker := replacePage(committed, 0, committed[0])
	badMarker[0].Bytes[PayloadSize] = 0xff
	if got, e := Unpack(int64(len(frame)), badMarker); !errors.Is(e, ErrUncommittedFragment) || got != nil {
		t.Fatalf("marker=%x %v", got, e)
	}
	wrongOrder := append([]nandpageprogramcuts.PageState(nil), committed...)
	wrongOrder[0], wrongOrder[1] = wrongOrder[1], wrongOrder[0]
	if got, e := Unpack(int64(len(frame)), wrongOrder); !errors.Is(e, ftlmetadatacheckpointrecord.ErrMagic) || got != nil {
		t.Fatalf("reordered pages=%x %v", got, e)
	}
	duplicated := append([]nandpageprogramcuts.PageState(nil), committed...)
	duplicated[1] = duplicated[0]
	if got, e := Unpack(int64(len(frame)), duplicated); !errors.Is(e, ftlmetadatacheckpointrecord.ErrChecksum) || got != nil {
		t.Fatalf("duplicated page=%x %v", got, e)
	}
	emptyFrame, err := hex.DecodeString(goldenByName(t, goldens, "empty").FrameHex)
	if err != nil {
		t.Fatal(err)
	}
	emptyPages := mustPack(t, emptyFrame)
	substituted := replacePage(committed, 2, committedPages(emptyPages)[0])
	if got, e := Unpack(int64(len(frame)), substituted); !errors.Is(e, ftlmetadatacheckpointrecord.ErrChecksum) || got != nil {
		t.Fatalf("substituted page=%x %v", got, e)
	}
	firstError := replacePage(committed, 0, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize), Programmed: true})
	firstError[1].Bytes = firstError[1].Bytes[:SlotSize-1]
	if got, e := Unpack(int64(len(frame)), firstError); !errors.Is(e, ErrUncommittedFragment) || got != nil {
		t.Fatalf("input-order error=%x %v", got, e)
	}
	badFrame := append([]byte(nil), frame...)
	badFrame[20] ^= 1
	badPages := rawCommittedPages(badFrame)
	if got, e := Unpack(int64(len(badFrame)), badPages); !errors.Is(e, ftlmetadatacheckpointrecord.ErrChecksum) || got != nil {
		t.Fatalf("complete codec error=%x %v", got, e)
	}
	if got, e := Pack(badFrame); !errors.Is(e, ftlmetadatacheckpointrecord.ErrChecksum) || got != nil {
		t.Fatalf("Pack codec error=%x %v", got, e)
	}
}

func TestMinToMaxFrameWidths(t *testing.T) {
	goldens := readCheckpointGoldens(t)
	for _, name := range []string{"empty", "full-64-owner-frame"} {
		frame, _ := hex.DecodeString(goldenByName(t, goldens, name).FrameHex)
		pages, err := Pack(frame)
		if err != nil {
			t.Fatal(err)
		}
		got, err := Unpack(int64(len(frame)), committedPages(pages))
		if err != nil || !reflect.DeepEqual(got, frame) {
			t.Fatalf("%s size %d: %v", name, len(frame), err)
		}
	}
	if _, err := Unpack(15, nil); !errors.Is(err, ErrFrameWidth) {
		t.Fatalf("minimum width error=%v", err)
	}
	if _, err := Unpack(ftlmetadatacheckpointrecord.MaxFrameSize+1, nil); !errors.Is(err, ErrFrameWidth) {
		t.Fatalf("maximum width error=%v", err)
	}
}

func TestUnpackFrameEveryTailAlignmentMatchesIndependentAssembly(t *testing.T) {
	for width := int(ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize); width <= ftlmetadatacheckpointrecord.MaxFrameSize; width++ {
		t.Run(strconv.Itoa(width), func(t *testing.T) {
			frame := make([]byte, width)
			for index := range frame {
				frame[index] = byte(index*37 + width)
			}
			pages := rawCommittedPages(frame)
			got, err := UnpackFrame(int64(width), pages)
			if err != nil || !bytes.Equal(got, independentAssembly(width, pages)) || !bytes.Equal(got, frame) {
				t.Fatalf("UnpackFrame width=%d got=%x err=%v", width, got, err)
			}
			for index := range pages {
				pages[index].Bytes[0] ^= 0xff
			}
			if !bytes.Equal(got, frame) {
				t.Fatalf("UnpackFrame width=%d retained physical page storage", width)
			}
		})
	}
}

func TestUnpackFramePhysicalRefusalsAndOrder(t *testing.T) {
	frame := make([]byte, ftlmetadatacheckpointrecord.MaxFrameSize)
	for index := range frame {
		frame[index] = byte(index)
	}
	committed := rawCommittedPages(frame)
	cases := []struct {
		name  string
		width int64
		pages []nandpageprogramcuts.PageState
		want  error
	}{
		{"width before page count", 15, nil, ErrFrameWidth},
		{"page count", int64(len(frame)), committed[:len(committed)-1], ErrPageCount},
		{"page width", int64(len(frame)), replacePage(committed, 0, nandpageprogramcuts.PageState{Bytes: make([]byte, SlotSize-1), Programmed: true}), ErrPageWidth},
		{"uncommitted page", int64(len(frame)), replacePage(committed, 0, nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize)}), ErrUncommittedFragment},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := UnpackFrame(test.width, test.pages)
			if err != test.want || got != nil {
				t.Fatalf("UnpackFrame=%x/%v want nil/%v", got, err, test.want)
			}
		})
	}
	badPadding := append([]nandpageprogramcuts.PageState(nil), committed...)
	badPadding[len(badPadding)-1] = clonePhysicalPage(badPadding[len(badPadding)-1])
	used := len(frame) - (len(badPadding)-1)*PayloadSize
	badPadding[len(badPadding)-1].Bytes[used] = 0
	if got, err := UnpackFrame(int64(len(frame)), badPadding); err != ErrPadding || got != nil {
		t.Fatalf("padding=%x/%v", got, err)
	}
	firstRefusal := append([]nandpageprogramcuts.PageState(nil), committed...)
	firstRefusal[0] = nandpageprogramcuts.PageState{Bytes: erasedBytes(SlotSize), Programmed: true}
	firstRefusal[1].Bytes = firstRefusal[1].Bytes[:SlotSize-1]
	if got, err := UnpackFrame(int64(len(frame)), firstRefusal); err != ErrUncommittedFragment || got != nil {
		t.Fatalf("input-order precedence=%x/%v", got, err)
	}
}

func TestUnpackFrameLeavesCodecInterpretationToCaller(t *testing.T) {
	v2 := make([]byte, 68)
	copy(v2[:4], "FTLC")
	v2[4], v2[5], v2[6], v2[7] = 2, 1, 1, 2
	for index := 12; index < 64; index++ {
		v2[index] = byte(index)
	}
	v2[64], v2[65], v2[66], v2[67] = 1, 2, 3, 4
	pages := rawCommittedPages(v2)
	got, err := UnpackFrame(int64(len(v2)), pages)
	if err != nil || !bytes.Equal(got, v2) {
		t.Fatalf("raw FTLC v2=%x/%v", got, err)
	}
	if _, err := ftlmetadatacheckpointrecord.Decode(got); err != ftlmetadatacheckpointrecord.ErrVersion {
		t.Fatalf("legacy v1 codec refusal=%v", err)
	}
	legacy, err := Unpack(int64(len(v2)), pages)
	if err != ftlmetadatacheckpointrecord.ErrVersion || legacy != nil {
		t.Fatalf("legacy Unpack(v2)=%x/%v, want nil/ErrVersion", legacy, err)
	}

	valid, err := hex.DecodeString(goldenByName(t, readCheckpointGoldens(t), "empty").FrameHex)
	if err != nil {
		t.Fatal(err)
	}
	valid[len(valid)-1] ^= 0x80
	got, err = UnpackFrame(int64(len(valid)), rawCommittedPages(valid))
	if err != nil || !bytes.Equal(got, valid) {
		t.Fatalf("raw bad-checksum frame=%x/%v", got, err)
	}
	if _, err := Unpack(int64(len(valid)), rawCommittedPages(valid)); err != ftlmetadatacheckpointrecord.ErrChecksum {
		t.Fatalf("legacy codec checksum error=%v", err)
	}
}

func FuzzPackUnpack(f *testing.F) {
	goldens := readCheckpointGoldens(f)
	for _, g := range goldens {
		frame, _ := hex.DecodeString(g.FrameHex)
		f.Add(frame)
	}
	f.Fuzz(func(t *testing.T, frame []byte) {
		if len(frame) > ftlmetadatacheckpointrecord.MaxFrameSize {
			t.Skip()
		}
		pages, err := Pack(frame)
		if err != nil {
			if pages != nil {
				t.Fatal("Pack refusal returned pages")
			}
			return
		}
		physical := committedPages(pages)
		got, err := Unpack(int64(len(frame)), physical)
		if err != nil || !reflect.DeepEqual(got, frame) {
			t.Fatalf("round trip %v", err)
		}
	})
}

func FuzzPackFrame(f *testing.F) {
	for _, width := range []int{16, 17, 51, 52, 53, 67, 68, 69, ftlmetadatacheckpointrecord.MaxFrameSize} {
		frame := make([]byte, width)
		for i := range frame {
			frame[i] = byte(i*23 + width)
		}
		f.Add(frame)
	}
	f.Add([]byte("FTLC\x02\x01\x01\x02"))
	f.Fuzz(func(t *testing.T, frame []byte) {
		minimum := ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize
		if len(frame) < minimum || len(frame) > ftlmetadatacheckpointrecord.MaxFrameSize {
			pages, err := PackFrame(frame)
			if pages != nil || err != ErrFrameWidth {
				t.Fatalf("PackFrame invalid width %d = %d pages, %v", len(frame), len(pages), err)
			}
			return
		}
		original := append([]byte(nil), frame...)
		pages, err := PackFrame(frame)
		if err != nil || !reflect.DeepEqual(pages, independentPack(len(frame), original)) {
			t.Fatalf("PackFrame width %d differs from independent slicer: %v", len(frame), err)
		}
		for i := range frame {
			frame[i] ^= 0xff
		}
		for index := range pages {
			start := index * PayloadSize
			end := start + PayloadSize
			if end > len(original) {
				end = len(original)
			}
			if !bytes.Equal(pages[index][:end-start], original[start:end]) {
				t.Fatalf("PackFrame output detached from input at page %d", index)
			}
		}
		pages[0][0] ^= 0xff
		if frame[0] != original[0]^0xff {
			t.Fatal("mutating output changed the caller input")
		}
	})
}

func FuzzUnpackFrame(f *testing.F) {
	f.Add(make([]byte, ftlmetadatacheckpointrecord.HeaderSize+ftlmetadatacheckpointrecord.ChecksumSize))
	f.Add(make([]byte, ftlmetadatacheckpointrecord.MaxFrameSize))
	f.Add(append([]byte{0, 0}, make([]byte, ftlmetadatacheckpointrecord.HeaderSize+ftlmetadatacheckpointrecord.ChecksumSize-2)...))
	f.Add(append([]byte{1, 2}, make([]byte, ftlmetadatacheckpointrecord.HeaderSize+ftlmetadatacheckpointrecord.ChecksumSize-2)...))
	for width := ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize; width <= ftlmetadatacheckpointrecord.MaxFrameSize; width += PayloadSize {
		f.Add(make([]byte, width))
	}
	f.Fuzz(func(t *testing.T, frame []byte) {
		if len(frame) > ftlmetadatacheckpointrecord.MaxFrameSize {
			if got, err := UnpackFrame(int64(len(frame)), nil); err != ErrFrameWidth || got != nil {
				t.Fatalf("oversized frame=%x/%v", got, err)
			}
			return
		}
		if len(frame) < ftlmetadatacheckpointrecord.HeaderSize+ftlmetadatacheckpointrecord.ChecksumSize {
			if got, err := UnpackFrame(int64(len(frame)), nil); err != ErrFrameWidth || got != nil {
				t.Fatalf("undersized frame=%x/%v", got, err)
			}
			return
		}
		pages := rawCommittedPages(frame)
		got, err := UnpackFrame(int64(len(frame)), pages)
		if err != nil || !bytes.Equal(got, independentAssembly(len(frame), pages)) || !bytes.Equal(got, frame) {
			t.Fatalf("assembly width=%d err=%v", len(frame), err)
		}
		mutated := mutatePhysicalInput(frame, pages)
		wantErr := independentPhysicalRefusal(int64(len(frame)), mutated)
		got, err = UnpackFrame(int64(len(frame)), mutated)
		if err != wantErr {
			t.Fatalf("physical refusal=%v, independent first-refusal model=%v", err, wantErr)
		}
		if wantErr != nil && got != nil {
			t.Fatalf("physical refusal returned bytes %x", got)
		}
		if wantErr == nil && !bytes.Equal(got, independentAssembly(len(frame), mutated)) {
			t.Fatalf("mutated physical assembly differs from independent bytes")
		}
	})
}

func mutatePhysicalInput(frame []byte, pages []nandpageprogramcuts.PageState) []nandpageprogramcuts.PageState {
	mutated := make([]nandpageprogramcuts.PageState, len(pages))
	for i, page := range pages {
		mutated[i] = clonePhysicalPage(page)
	}
	selector := byte(0)
	if len(frame) > 0 {
		selector = frame[0]
	}
	primary := int(selector) % len(mutated)
	if len(mutated) > 1 {
		primary %= len(mutated) - 1
	}
	if len(frame) > 1 {
		switch frame[1] & 3 {
		case 0:
			mutated[primary].Bytes = mutated[primary].Bytes[:SlotSize-1]
		case 1:
			mutated[primary].Bytes[PayloadSize] = 1
		case 2:
			mutated[primary].Programmed = false
		}
	}
	if len(mutated) > 1 {
		last := len(mutated) - 1
		mutated[last].Bytes = mutated[last].Bytes[:SlotSize-1]
	}
	return mutated
}

func independentPhysicalRefusal(frameBytes int64, pages []nandpageprogramcuts.PageState) error {
	if frameBytes < 16 || frameBytes > int64(ftlmetadatacheckpointrecord.MaxFrameSize) {
		return ErrFrameWidth
	}
	expected := int((frameBytes + PayloadSize - 1) / PayloadSize)
	if len(pages) != expected {
		return ErrPageCount
	}
	for i, page := range pages {
		if len(page.Bytes) != SlotSize {
			return ErrPageWidth
		}
		if !page.Programmed || page.Bytes[PayloadSize] != 0 {
			return ErrUncommittedFragment
		}
		if i == expected-1 {
			used := int(frameBytes) - i*PayloadSize
			for _, value := range page.Bytes[used:PayloadSize] {
				if value != 0xff {
					return ErrPadding
				}
			}
		}
	}
	return nil
}

func independentAssembly(width int, pages []nandpageprogramcuts.PageState) []byte {
	result := make([]byte, width)
	for index := range result {
		result[index] = pages[index/PayloadSize].Bytes[index%PayloadSize]
	}
	return result
}

func clonePhysicalPage(page nandpageprogramcuts.PageState) nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
}

func readCheckpointGoldens(t testing.TB) []checkpointGolden {
	t.Helper()
	data, err := os.ReadFile("../ftl-metadata-checkpoint-record/testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var doc checkpointGoldenDocument
	if err := json.Unmarshal(data, &doc); err != nil {
		t.Fatal(err)
	}
	return doc.Frames
}
func goldenByName(t testing.TB, goldens []checkpointGolden, name string) checkpointGolden {
	t.Helper()
	for _, g := range goldens {
		if g.Name == name {
			return g
		}
	}
	t.Fatalf("missing checkpoint golden %q", name)
	return checkpointGolden{}
}
func committedPages(pages [][SlotSize]byte) []nandpageprogramcuts.PageState {
	result := make([]nandpageprogramcuts.PageState, len(pages))
	for i, p := range pages {
		result[i] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), p[:]...), Programmed: true}
	}
	return result
}
func independentPack(width int, frame []byte) [][SlotSize]byte {
	count := (width + PayloadSize - 1) / PayloadSize
	result := make([][SlotSize]byte, count)
	for index := range result {
		for offset := 0; offset < PayloadSize; offset++ {
			result[index][offset] = 0xff
		}
		start := index * PayloadSize
		end := start + PayloadSize
		if end > width {
			end = width
		}
		copy(result[index][:], frame[start:end])
		result[index][PayloadSize] = 0
	}
	return result
}
func mustPack(t testing.TB, frame []byte) [][SlotSize]byte {
	t.Helper()
	pages, err := Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	return pages
}
func rawCommittedPages(frame []byte) []nandpageprogramcuts.PageState {
	count := (len(frame) + PayloadSize - 1) / PayloadSize
	result := make([][SlotSize]byte, count)
	for i := range result {
		for j := 0; j < PayloadSize; j++ {
			result[i][j] = 0xff
		}
		start, end := i*PayloadSize, (i+1)*PayloadSize
		if end > len(frame) {
			end = len(frame)
		}
		copy(result[i][:end-start], frame[start:end])
		result[i][PayloadSize] = 0
	}
	return committedPages(result)
}
func erasedBytes(size int) []byte {
	result := make([]byte, size)
	for i := range result {
		result[i] = 0xff
	}
	return result
}
func replacePage(pages []nandpageprogramcuts.PageState, index int, page nandpageprogramcuts.PageState) []nandpageprogramcuts.PageState {
	result := make([]nandpageprogramcuts.PageState, len(pages))
	for i, source := range pages {
		result[i] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), source.Bytes...), Programmed: source.Programmed}
	}
	result[index] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	return result
}
