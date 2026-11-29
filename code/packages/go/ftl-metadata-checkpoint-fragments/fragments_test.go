package ftlmetadatacheckpointfragments

import (
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"reflect"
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
			if cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete {
				if unpackErr != nil || !reflect.DeepEqual(got, frame) {
					t.Fatalf("page %d durable cut %#v: %v", pageIndex, cut, unpackErr)
				}
			} else if !errors.Is(unpackErr, ErrUncommittedFragment) || got != nil {
				t.Fatalf("page %d torn cut %#v = %x %v", pageIndex, cut, got, unpackErr)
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
