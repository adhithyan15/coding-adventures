package storageslottedpage

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"math/rand"
	"testing"
)

const modelPageLimit = 65_536

// modelEncode is an independent byte layout model using integer offsets and
// per-byte payload writes rather than the runtime's copy operations.
func modelEncode(width int, slots []Slot) ([]byte, error) {
	if width < 12 || width > modelPageLimit {
		return nil, ErrPageWidth
	}
	directoryEnd := 12 + 8*len(slots)
	if directoryEnd > width {
		return nil, ErrSlotCount
	}
	page := make([]byte, width)
	page[0], page[1], page[2], page[3], page[4] = 'D', 'B', 'S', 'P', 1
	binary.LittleEndian.PutUint32(page[8:12], uint32(len(slots)))
	end := width
	for ordinal, slot := range slots {
		if !slot.Live {
			if len(slot.Data) != 0 {
				return nil, ErrRemovedPayload
			}
			continue
		}
		if len(slot.Data) > end-directoryEnd {
			return nil, ErrPageFull
		}
		start := end - len(slot.Data)
		directory := 12 + ordinal*8
		binary.LittleEndian.PutUint32(page[directory:directory+4], uint32(start))
		binary.LittleEndian.PutUint32(page[directory+4:directory+8], uint32(len(slot.Data)))
		for i := 0; i < len(slot.Data); i++ {
			page[start+i] = slot.Data[i]
		}
		end = start
	}
	return page, nil
}

func modelDecode(page []byte) ([]Slot, error) {
	width := len(page)
	if width < 12 || width > modelPageLimit {
		return nil, ErrPageWidth
	}
	if page[0] != 'D' || page[1] != 'B' || page[2] != 'S' || page[3] != 'P' {
		return nil, ErrPageMagic
	}
	if page[4] != 1 {
		return nil, ErrPageVersion
	}
	if page[5] != 0 || page[6] != 0 || page[7] != 0 {
		return nil, ErrReserved
	}
	count := uint64(binary.LittleEndian.Uint32(page[8:12]))
	if count > uint64((width-12)/8) {
		return nil, ErrSlotCount
	}
	directoryEnd := 12 + int(count)*8
	end := width
	slots := make([]Slot, int(count))
	for ordinal := range slots {
		directory := 12 + ordinal*8
		offset := uint64(binary.LittleEndian.Uint32(page[directory : directory+4]))
		length := uint64(binary.LittleEndian.Uint32(page[directory+4 : directory+8]))
		if offset == 0 && length == 0 {
			continue
		}
		if length > uint64(end-directoryEnd) || offset != uint64(end)-length || offset == 0 {
			return nil, ErrSlotPlacement
		}
		start := int(offset)
		payload := make([]byte, int(length))
		for i := range payload {
			payload[i] = page[start+i]
		}
		slots[ordinal] = Slot{Live: true, Data: payload}
		end = start
	}
	for i := directoryEnd; i < end; i++ {
		if page[i] != 0 {
			return nil, ErrPageGap
		}
	}
	if len(slots) == 0 {
		return nil, nil
	}
	return slots, nil
}

func compareDecodeToModel(t *testing.T, page []byte) {
	t.Helper()
	want, wantErr := modelDecode(page)
	got, gotErr := Decode(page)
	if !errors.Is(gotErr, wantErr) {
		t.Fatalf("Decode error %v, model %v", gotErr, wantErr)
	}
	if wantErr == nil && !sameSlots(got, want) {
		t.Fatalf("Decode=%#v, model=%#v", got, want)
	}
}

func sameSlots(left, right []Slot) bool {
	if len(left) != len(right) {
		return false
	}
	for i := range left {
		if left[i].Live != right[i].Live || !bytes.Equal(left[i].Data, right[i].Data) {
			return false
		}
	}
	return true
}

func TestExactCanonicalLayoutAndLiveEmpty(t *testing.T) {
	slots := []Slot{{Live: true, Data: []byte("A")}, {}, {Live: true}, {Live: true, Data: []byte("BC")}}
	want, err := modelEncode(48, slots)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Encode(48, slots)
	if err != nil {
		t.Fatalf("Encode error: %v", err)
	}
	if binary.LittleEndian.Uint32(got[12:16]) != 47 || binary.LittleEndian.Uint32(got[16:20]) != 1 ||
		binary.LittleEndian.Uint32(got[20:24]) != 0 || binary.LittleEndian.Uint32(got[24:28]) != 0 ||
		binary.LittleEndian.Uint32(got[28:32]) != 47 || binary.LittleEndian.Uint32(got[32:36]) != 0 ||
		binary.LittleEndian.Uint32(got[36:40]) != 45 || binary.LittleEndian.Uint32(got[40:44]) != 2 {
		t.Fatalf("unexpected stable directory: %x", got[12:44])
	}
	decoded, err := Decode(got)
	if err != nil || !sameSlots(decoded, slots) {
		t.Fatalf("Decode=%#v, %v; want %#v", decoded, err, slots)
	}
	if !decoded[2].Live || decoded[1].Live {
		t.Fatalf("empty live slot collapsed with tombstone: %#v", decoded)
	}
	if !bytes.Equal(got, want) {
		t.Fatalf("Encode=%x; model=%x", got, want)
	}
	compareDecodeToModel(t, got)
}

func TestExactFillAndEmptyPage(t *testing.T) {
	emptyRecord, err := Encode(20, []Slot{{Live: true}})
	if err != nil {
		t.Fatal(err)
	}
	if binary.LittleEndian.Uint32(emptyRecord[12:16]) != 20 || binary.LittleEndian.Uint32(emptyRecord[16:20]) != 0 {
		t.Fatalf("empty record at exclusive page end has directory %x", emptyRecord[12:20])
	}
	decodedEmptyRecord, err := Decode(emptyRecord)
	if err != nil || len(decodedEmptyRecord) != 1 || !decodedEmptyRecord[0].Live {
		t.Fatalf("empty record decode=%#v, %v", decodedEmptyRecord, err)
	}
	page, err := Encode(32, []Slot{{Live: true, Data: []byte("abcdefghijkl")}})
	if err != nil {
		t.Fatal(err)
	}
	if binary.LittleEndian.Uint32(page[12:16]) != 20 || binary.LittleEndian.Uint32(page[16:20]) != 12 {
		t.Fatalf("exact fill directory=%x", page[12:20])
	}
	if got, err := Decode(page); err != nil || string(got[0].Data) != "abcdefghijkl" {
		t.Fatalf("exact fill Decode=%#v, %v", got, err)
	}
	empty, err := Encode(12, nil)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := Decode(empty)
	if err != nil || decoded != nil {
		t.Fatalf("empty page Decode=%#v, %v", decoded, err)
	}
}

func TestLargestPageWidthAndDirectoryLimit(t *testing.T) {
	maximumWidth := modelPageLimit
	fullPayload := bytes.Repeat([]byte{0xA5}, maximumWidth-20)
	page, err := Encode(int64(maximumWidth), []Slot{{Live: true, Data: fullPayload}})
	if err != nil {
		t.Fatal(err)
	}
	if len(page) != maximumWidth || binary.LittleEndian.Uint32(page[12:16]) != 20 || binary.LittleEndian.Uint32(page[16:20]) != uint32(len(fullPayload)) {
		t.Fatalf("maximum-width page header/extent is invalid")
	}
	decoded, err := Decode(page)
	if err != nil || !bytes.Equal(decoded[0].Data, fullPayload) {
		t.Fatalf("maximum-width decode length=%d, err=%v", len(decoded), err)
	}
	if _, err := Decode(make([]byte, maximumWidth+1)); !errors.Is(err, ErrPageWidth) {
		t.Fatalf("one-past maximum decode width error=%v", err)
	}
	maxSlots := (maximumWidth - 12) / 8
	tombstones := make([]Slot, maxSlots)
	page, err = Encode(int64(maximumWidth), tombstones)
	if err != nil {
		t.Fatalf("maximum directory count: %v", err)
	}
	decoded, err = Decode(page)
	if err != nil || len(decoded) != maxSlots {
		t.Fatalf("maximum directory decode count=%d, err=%v", len(decoded), err)
	}
	if _, err := Encode(int64(maximumWidth), make([]Slot, maxSlots+1)); !errors.Is(err, ErrSlotCount) {
		t.Fatalf("one-past directory count error=%v", err)
	}
}

func TestEncodeRefusalPrecedence(t *testing.T) {
	for _, test := range []struct {
		name  string
		width int64
		slots []Slot
		want  error
	}{
		{"width before payload", 11, []Slot{{Data: []byte{1}}}, ErrPageWidth},
		{"directory before slot content", 12, []Slot{{Data: []byte{1}}}, ErrSlotCount},
		{"ordinal removed payload before later full", 28, []Slot{{Data: []byte{1}}, {Live: true, Data: bytes.Repeat([]byte{2}, 20)}}, ErrRemovedPayload},
		{"ordinal full before later removed payload", 28, []Slot{{Live: true, Data: bytes.Repeat([]byte{1}, 20)}, {Data: []byte{2}}}, ErrPageFull},
		{"page full", 28, []Slot{{Live: true, Data: bytes.Repeat([]byte{1}, 9)}}, ErrPageFull},
		{"signed max width", math.MaxInt64, nil, ErrPageWidth},
		{"signed min width", math.MinInt64, nil, ErrPageWidth},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Encode(test.width, test.slots)
			if got != nil || !errors.Is(err, test.want) {
				t.Fatalf("Encode=%x, %v; want nil,%v", got, err, test.want)
			}
		})
	}
}

func TestDecodeRefusalPrecedenceAndCorruptions(t *testing.T) {
	valid, err := Encode(48, []Slot{{Live: true, Data: []byte("x")}, {Live: true}})
	if err != nil {
		t.Fatal(err)
	}
	check := func(name string, mutate func([]byte), want error) {
		t.Helper()
		t.Run(name, func(t *testing.T) {
			page := append([]byte(nil), valid...)
			mutate(page)
			got, err := Decode(page)
			if got != nil || !errors.Is(err, want) {
				t.Fatalf("Decode=%#v, %v; want nil,%v", got, err, want)
			}
		})
	}
	check("magic before version", func(p []byte) { p[0] = 'X'; p[4] = 2 }, ErrPageMagic)
	check("version before reserved", func(p []byte) { p[4] = 2; p[5] = 1 }, ErrPageVersion)
	check("reserved before count", func(p []byte) { p[5] = 1; binary.LittleEndian.PutUint32(p[8:12], 99) }, ErrReserved)
	check("count before entries", func(p []byte) { binary.LittleEndian.PutUint32(p[8:12], 99) }, ErrSlotCount)
	check("wrong offset", func(p []byte) { binary.LittleEndian.PutUint32(p[12:16], 28) }, ErrSlotPlacement)
	check("wrong length", func(p []byte) { binary.LittleEndian.PutUint32(p[16:20], 2) }, ErrSlotPlacement)
	check("wrong empty offset", func(p []byte) { binary.LittleEndian.PutUint32(p[20:24], 46) }, ErrSlotPlacement)
	check("nonzero gap", func(p []byte) { p[30] = 1 }, ErrPageGap)
	if _, err := Decode(nil); !errors.Is(err, ErrPageWidth) {
		t.Fatalf("nil width error=%v", err)
	}
	if _, err := Decode(valid[:11]); !errors.Is(err, ErrPageWidth) {
		t.Fatalf("short width error=%v", err)
	}
	emptyDirectory := make([]byte, 20)
	copy(emptyDirectory, []byte{'D', 'B', 'S', 'P', 1})
	emptyDirectory[12] = 1
	if _, err := Decode(emptyDirectory); !errors.Is(err, ErrPageGap) {
		t.Fatalf("empty-directory gap error=%v", err)
	}
	compareDecodeToModel(t, valid)
}

func TestReturnedPayloadsDoNotAliasInputsOrPages(t *testing.T) {
	input := []byte("data")
	page, err := Encode(32, []Slot{{Live: true, Data: input}})
	if err != nil {
		t.Fatal(err)
	}
	input[0] = 'X'
	if string(page[28:32]) != "data" {
		t.Fatalf("page aliases input: %q", page[28:32])
	}
	decoded, err := Decode(page)
	if err != nil {
		t.Fatal(err)
	}
	page[28] = 'Y'
	if string(decoded[0].Data) != "data" {
		t.Fatalf("decoded payload aliases page: %q", decoded[0].Data)
	}
	decoded[0].Data[1] = 'Z'
	if string(page[28:32]) != "Yata" {
		t.Fatalf("payload mutation changed page: %q", page[28:32])
	}
}

func TestIndependentFiniteWidthAndSlotModel(t *testing.T) {
	for width := 12; width <= 64; width++ {
		for count := 0; count <= (width-12)/8; count++ {
			for seed := 0; seed < 64; seed++ {
				slots := make([]Slot, count)
				for i := range slots {
					state := (seed + 3*i) % 5
					switch state {
					case 0:
						slots[i] = Slot{}
					case 1:
						slots[i] = Slot{Live: true}
					default:
						slots[i] = Slot{Live: true, Data: bytes.Repeat([]byte{byte(i + seed)}, (state+i)%4)}
					}
				}
				want, wantErr := modelEncode(width, slots)
				got, gotErr := Encode(int64(width), slots)
				if !errors.Is(gotErr, wantErr) || !bytes.Equal(got, want) {
					t.Fatalf("width=%d count=%d seed=%d got=%x err=%v want=%x err=%v", width, count, seed, got, gotErr, want, wantErr)
				}
				if wantErr == nil {
					compareDecodeToModel(t, got)
				}
			}
		}
	}
}

func TestSeededRoundTripsAndCrossedDirectory(t *testing.T) {
	rng := rand.New(rand.NewSource(11011))
	for run := 0; run < 5000; run++ {
		width := 20 + rng.Intn(512)
		count := rng.Intn((width-12)/8 + 1)
		slots := make([]Slot, count)
		for i := range slots {
			if rng.Intn(4) == 0 {
				continue
			}
			data := make([]byte, rng.Intn(12))
			_, _ = rng.Read(data)
			slots[i] = Slot{Live: true, Data: data}
		}
		want, wantErr := modelEncode(width, slots)
		got, gotErr := Encode(int64(width), slots)
		if !errors.Is(gotErr, wantErr) || !bytes.Equal(got, want) {
			t.Fatalf("seed %d encode mismatch", run)
		}
		if wantErr == nil {
			compareDecodeToModel(t, got)
		}
	}
	valid, err := Encode(48, []Slot{{Live: true, Data: []byte("a")}, {}, {Live: true}})
	if err != nil {
		t.Fatal(err)
	}
	crossed := append([]byte(nil), valid...)
	copy(crossed[12:20], crossed[20:28])
	if _, err := Decode(crossed); !errors.Is(err, ErrSlotPlacement) {
		t.Fatalf("crossed entries error=%v", err)
	}
}

func FuzzDecodeMatchesIndependentModel(f *testing.F) {
	seed, _ := Encode(48, []Slot{{Live: true, Data: []byte("a")}, {}, {Live: true, Data: []byte("bc")}})
	f.Add(seed)
	f.Add([]byte("DBSP"))
	f.Add(make([]byte, 12))
	f.Fuzz(func(t *testing.T, page []byte) {
		if len(page) > modelPageLimit {
			page = page[:modelPageLimit+1]
		}
		compareDecodeToModel(t, page)
	})
}

func ExampleEncode() {
	page, err := Encode(32, []Slot{{Live: true, Data: []byte("hi")}, {Live: false}})
	fmt.Println(len(page), err)
	// Output: 32 <nil>
}
