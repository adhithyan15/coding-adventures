package storagebplusleafpage

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"

	storagekeyvaluerecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

// The reference writer uses the format definition directly rather than calling
// either production codec.
func modelLeafEncode(width int, leaf Leaf) ([]byte, error) {
	if width < 36 || width > int(storagepagelayout.MaxPageBytes) {
		return nil, ErrLeafWidth
	}
	if leaf.NextPage != NoNextPage && (leaf.NextPage < 0 || uint64(leaf.NextPage) >= maximumPortableLink) {
		return nil, ErrNextPage
	}
	if len(leaf.Entries) > (width-36)/12 {
		return nil, storageslottedpage.ErrPageFull
	}
	remaining := width - 36 - len(leaf.Entries)*12
	for i, entry := range leaf.Entries {
		if i > 0 && bytes.Compare(leaf.Entries[i-1].Key, entry.Key) >= 0 {
			return nil, ErrKeyOrder
		}
		if len(entry.Key)+len(entry.Value) > remaining {
			return nil, storageslottedpage.ErrPageFull
		}
		remaining -= len(entry.Key) + len(entry.Value)
	}
	page := make([]byte, width)
	copy(page, "DBSP")
	page[4] = 1
	binary.LittleEndian.PutUint32(page[8:12], uint32(len(leaf.Entries)+1))
	directoryEnd := 12 + (len(leaf.Entries)+1)*8
	payloadEnd := width
	writeSlot := func(ordinal int, data []byte) {
		payloadEnd -= len(data)
		entry := 12 + ordinal*8
		binary.LittleEndian.PutUint32(page[entry:entry+4], uint32(payloadEnd))
		binary.LittleEndian.PutUint32(page[entry+4:entry+8], uint32(len(data)))
		copy(page[payloadEnd:], data)
	}
	header := make([]byte, 16)
	copy(header, "DBBL")
	header[4] = 1
	if leaf.NextPage != NoNextPage {
		binary.LittleEndian.PutUint64(header[8:], uint64(leaf.NextPage)+1)
	}
	writeSlot(0, header)
	for i, entry := range leaf.Entries {
		record := make([]byte, 4+len(entry.Key)+len(entry.Value))
		binary.LittleEndian.PutUint32(record, uint32(len(entry.Key)))
		copy(record[4:], entry.Key)
		copy(record[4+len(entry.Key):], entry.Value)
		writeSlot(i+1, record)
	}
	_ = directoryEnd
	return page, nil
}

func assertLeafEqual(t *testing.T, got, want Leaf) {
	t.Helper()
	if got.NextPage != want.NextPage || len(got.Entries) != len(want.Entries) {
		t.Fatalf("leaf mismatch: got %#v want %#v", got, want)
	}
	for i := range got.Entries {
		if !bytes.Equal(got.Entries[i].Key, want.Entries[i].Key) || !bytes.Equal(got.Entries[i].Value, want.Entries[i].Value) {
			t.Fatalf("entry %d mismatch", i)
		}
	}
}

func TestCanonicalImagesAgainstIndependentModel(t *testing.T) {
	cases := []struct {
		width int
		leaf  Leaf
	}{
		{36, Leaf{NextPage: NoNextPage}},
		{64, Leaf{NextPage: 0, Entries: []Entry{{Key: []byte{}, Value: []byte{}}}}},
		{128, Leaf{NextPage: 17, Entries: []Entry{{[]byte{0}, []byte("zero")}, {[]byte{0, 0}, []byte("prefix")}, {[]byte{0xff}, []byte{0, 1, 2}}}}},
		{256, Leaf{NextPage: NoNextPage, Entries: []Entry{{[]byte("a"), []byte("x")}, {[]byte("b"), []byte("y")}}}},
	}
	for i, tc := range cases {
		want, wantErr := modelLeafEncode(tc.width, tc.leaf)
		got, gotErr := Encode(int64(tc.width), tc.leaf)
		if !errors.Is(gotErr, wantErr) {
			t.Fatalf("case %d encode error %v, want %v", i, gotErr, wantErr)
		}
		if gotErr != nil {
			continue
		}
		if !bytes.Equal(got, want) {
			t.Fatalf("case %d image differs from byte model", i)
		}
		decoded, err := Decode(want)
		if err != nil {
			t.Fatalf("case %d decode: %v", i, err)
		}
		assertLeafEqual(t, decoded, tc.leaf)
	}
}

func TestEncodeErrorPrecedenceAndBudget(t *testing.T) {
	if got, err := Encode(35, Leaf{NextPage: -2}); got != nil || !errors.Is(err, ErrLeafWidth) {
		t.Fatalf("width precedence: %v %v", got, err)
	}
	if got, err := Encode(64, Leaf{NextPage: -2}); got != nil || !errors.Is(err, ErrNextPage) {
		t.Fatalf("link precedence: %v %v", got, err)
	}
	if got, err := Encode(48, Leaf{NextPage: NoNextPage, Entries: []Entry{{Key: []byte("a")}, {Key: []byte("a")}}}); got != nil || !errors.Is(err, storageslottedpage.ErrPageFull) {
		t.Fatalf("directory budget must precede order: %v %v", got, err)
	}
	if got, err := Encode(64, Leaf{NextPage: NoNextPage, Entries: []Entry{{Key: []byte("b")}, {Key: []byte("a")}}}); got != nil || !errors.Is(err, ErrKeyOrder) {
		t.Fatalf("order before payload: %v %v", got, err)
	}
	if got, err := Encode(36, Leaf{NextPage: NoNextPage, Entries: []Entry{{}}}); got != nil || !errors.Is(err, storageslottedpage.ErrPageFull) {
		t.Fatalf("entry directory budget: %v %v", got, err)
	}
	if got, err := Encode(64, Leaf{NextPage: NoNextPage, Entries: []Entry{{Key: make([]byte, 100)}}}); got != nil || !errors.Is(err, storageslottedpage.ErrPageFull) {
		t.Fatalf("payload budget: %v %v", got, err)
	}
	if got, err := Encode(64, Leaf{NextPage: int64(maximumPortableLink)}); got != nil || !errors.Is(err, ErrNextPage) {
		t.Fatalf("link maximum: %v %v", got, err)
	}
}

func TestDuplicateKeyRejected(t *testing.T) {
	got, err := Encode(128, Leaf{NextPage: NoNextPage, Entries: []Entry{{Key: []byte("same")}, {Key: []byte("same")}}})
	if got != nil || !errors.Is(err, ErrKeyOrder) {
		t.Fatal("duplicate key accepted: expected nil page and ErrKeyOrder")
	}
}

func TestLinkUsesHeaderBytesEightThroughFifteen(t *testing.T) {
	page, err := Encode(128, Leaf{NextPage: 0})
	if err != nil {
		t.Fatal(err)
	}
	slots, err := storageslottedpage.Decode(page)
	if err != nil {
		t.Fatal(err)
	}
	if got := binary.LittleEndian.Uint64(slots[0].Data[8:16]); got != 1 {
		t.Fatalf("link bytes [8:16] = %d, want 1", got)
	}
	decoded, err := Decode(page)
	if err != nil || decoded.NextPage != 0 {
		t.Fatalf("decode link: %#v %v", decoded, err)
	}
}

func malformedPage(t *testing.T, slots []storageslottedpage.Slot) []byte {
	t.Helper()
	page, err := storageslottedpage.Encode(128, slots)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func TestDecodeErrorsAndZeroResult(t *testing.T) {
	validHeader := make([]byte, 16)
	copy(validHeader, "DBBL")
	validHeader[4] = 1
	badMagic := append([]byte(nil), validHeader...)
	copy(badMagic, "NOPE")
	badVersion := append([]byte(nil), validHeader...)
	badVersion[4] = 2
	badReserved := append([]byte(nil), validHeader...)
	badReserved[7] = 1
	badLink := append([]byte(nil), validHeader...)
	binary.LittleEndian.PutUint64(badLink[8:], maximumPortableLink+1)
	badRecord, _ := storagekeyvaluerecord.Encode([]byte("b"), []byte("v"))
	dupRecord, _ := storagekeyvaluerecord.Encode([]byte("a"), []byte("v"))
	badSlotted := make([]byte, 64)
	cases := []struct {
		name string
		page []byte
		want error
	}{
		{"width", make([]byte, 35), ErrLeafWidth},
		{"slotted", badSlotted, storageslottedpage.ErrPageMagic},
		{"header length", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: validHeader[:15]}}), ErrLeafHeader},
		{"magic", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: badMagic}}), ErrLeafHeader},
		{"version", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: badVersion}}), ErrLeafHeader},
		{"reserved", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: badReserved}}), ErrLeafHeader},
		{"link", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: badLink}}), ErrNextPage},
		{"tombstone", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: validHeader}, {Live: false}}), ErrLeafSlot},
		{"record", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: validHeader}, {Live: true, Data: []byte{1}}}), storagekeyvaluerecord.ErrRecordWidth},
		{"order", malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: validHeader}, {Live: true, Data: badRecord}, {Live: true, Data: dupRecord}}), ErrKeyOrder},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Decode(tc.page)
			if !errors.Is(err, tc.want) {
				t.Fatalf("error %v want %v", err, tc.want)
			}
			if got.NextPage != 0 || got.Entries != nil {
				t.Fatalf("refusal returned nonzero leaf: %#v", got)
			}
		})
	}
	// Earlier invalid link precedes a later tombstone.
	if _, err := Decode(malformedPage(t, []storageslottedpage.Slot{{Live: true, Data: badLink}, {Live: false}})); !errors.Is(err, ErrNextPage) {
		t.Fatalf("link precedence: %v", err)
	}
}

func TestPortableLinkBoundariesAndDetachedData(t *testing.T) {
	for _, next := range []int64{NoNextPage, 0, int64(maximumPortableLink - 1)} {
		page, err := Encode(128, Leaf{NextPage: next})
		if err != nil {
			t.Fatalf("encode %d: %v", next, err)
		}
		got, err := Decode(page)
		if err != nil || got.NextPage != next {
			t.Fatalf("round trip %d: %#v %v", next, got, err)
		}
	}
	leaf := Leaf{NextPage: NoNextPage, Entries: []Entry{{Key: []byte("key"), Value: []byte("value")}}}
	page, err := Encode(128, leaf)
	if err != nil {
		t.Fatal(err)
	}
	page[0] ^= 0xff
	if leaf.Entries[0].Key[0] != 'k' {
		t.Fatal("Encode retained/aliased caller key")
	}
	page, err = Encode(128, leaf)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Decode(page)
	if err != nil {
		t.Fatal(err)
	}
	got.Entries[0].Key[0] = 'X'
	got.Entries[0].Value[0] = 'Y'
	again, err := Decode(page)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(again.Entries[0].Key, []byte("key")) || !bytes.Equal(again.Entries[0].Value, []byte("value")) {
		t.Fatal("Decode returned aliased page bytes")
	}
}

func TestFiniteAndSeededByteModel(t *testing.T) {
	for width := 36; width <= 160; width++ {
		for n := 0; n <= (width-36)/12; n++ {
			entries := make([]Entry, n)
			for i := range entries {
				entries[i] = Entry{Key: []byte{byte(i)}, Value: []byte{byte(width), byte(i)}}
			}
			leaf := Leaf{NextPage: int64(n), Entries: entries}
			want, wantErr := modelLeafEncode(width, leaf)
			got, gotErr := Encode(int64(width), leaf)
			if !errors.Is(gotErr, wantErr) || (gotErr == nil && !bytes.Equal(got, want)) {
				t.Fatalf("width=%d n=%d image/error mismatch", width, n)
			}
			if gotErr == nil {
				decoded, err := Decode(want)
				if err != nil {
					t.Fatal(err)
				}
				assertLeafEqual(t, decoded, leaf)
			}
		}
	}
	rng := rand.New(rand.NewSource(1301))
	for n := 0; n < 12000; n++ {
		width := 36 + rng.Intn(1024)
		count := rng.Intn((width-36)/12 + 1)
		entries := make([]Entry, count)
		for i := range entries {
			entries[i] = Entry{Key: []byte{byte(i >> 8), byte(i), byte(rng.Intn(256))}, Value: make([]byte, rng.Intn(5))}
			rng.Read(entries[i].Value)
		}
		leaf := Leaf{NextPage: int64(rng.Intn(100)), Entries: entries}
		want, wantErr := modelLeafEncode(width, leaf)
		got, gotErr := Encode(int64(width), leaf)
		if !errors.Is(gotErr, wantErr) || (gotErr == nil && !bytes.Equal(got, want)) {
			t.Fatalf("seed %d mismatch", n)
		}
		if gotErr == nil {
			decoded, err := Decode(want)
			if err != nil {
				t.Fatal(err)
			}
			assertLeafEqual(t, decoded, leaf)
		}
	}
}

func FuzzLeafMatchesByteModel(f *testing.F) {
	f.Add([]byte{1, 2, 3, 4, 5, 6}, uint16(128))
	f.Add([]byte{}, uint16(36))
	f.Add(bytes.Repeat([]byte{0xff}, 96), uint16(512))
	f.Fuzz(func(t *testing.T, input []byte, rawWidth uint16) {
		if len(input) > 4096 {
			t.Skip()
		}
		width := int(rawWidth)
		if width > 1024 {
			width = 1024
		}
		if width < 36 {
			width = 36 + width%64
		}
		count := len(input) / 2
		if count > (width-36)/12 {
			count = (width - 36) / 12
		}
		if count > 256 {
			count = 256
		}
		entries := make([]Entry, count)
		for i := range entries {
			entries[i] = Entry{Key: []byte{byte(i >> 8), byte(i), input[i*2]}, Value: []byte{input[i*2+1]}}
		}
		leaf := Leaf{NextPage: int64(len(input)), Entries: entries}
		want, wantErr := modelLeafEncode(width, leaf)
		got, gotErr := Encode(int64(width), leaf)
		if !errors.Is(gotErr, wantErr) || (gotErr == nil && !bytes.Equal(got, want)) {
			t.Fatal("encode differs from independent model")
		}
		if gotErr == nil {
			decoded, err := Decode(want)
			if err != nil {
				t.Fatal(err)
			}
			assertLeafEqual(t, decoded, leaf)
		}
	})
}
