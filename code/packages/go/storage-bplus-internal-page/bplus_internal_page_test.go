package storagebplusinternalpage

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

// modelEncode constructs each byte directly from the format definition.
func modelEncode(width int, node Internal) ([]byte, error) {
	if width < 36 || width > int(storagepagelayout.MaxPageBytes) {
		return nil, ErrInternalWidth
	}
	if !modelValidChild(node.LeftPage) {
		return nil, ErrChildPage
	}
	if len(node.Separators) > (width-36)/20 {
		return nil, storageslottedpage.ErrPageFull
	}
	remaining := width - 36 - len(node.Separators)*20
	for i, item := range node.Separators {
		if i > 0 && bytes.Compare(node.Separators[i-1].Key, item.Key) >= 0 {
			return nil, ErrKeyOrder
		}
		if !modelValidChild(item.RightPage) {
			return nil, ErrChildPage
		}
		if len(item.Key) > remaining {
			return nil, storageslottedpage.ErrPageFull
		}
		remaining -= len(item.Key)
	}
	page := make([]byte, width)
	copy(page, "DBSP")
	page[4] = 1
	binary.LittleEndian.PutUint32(page[8:12], uint32(len(node.Separators)+1))
	directoryEnd := 12 + (len(node.Separators)+1)*8
	payloadEnd := width
	put := func(ordinal int, data []byte) {
		payloadEnd -= len(data)
		off := 12 + ordinal*8
		binary.LittleEndian.PutUint32(page[off:off+4], uint32(payloadEnd))
		binary.LittleEndian.PutUint32(page[off+4:off+8], uint32(len(data)))
		copy(page[payloadEnd:], data)
	}
	header := make([]byte, 16)
	copy(header, "DBBI")
	header[4] = 1
	binary.LittleEndian.PutUint64(header[8:], uint64(node.LeftPage)+1)
	put(0, header)
	for i, item := range node.Separators {
		rec := make([]byte, 12+len(item.Key))
		binary.LittleEndian.PutUint32(rec, uint32(len(item.Key)))
		copy(rec[4:], item.Key)
		binary.LittleEndian.PutUint64(rec[4+len(item.Key):], uint64(item.RightPage)+1)
		put(i+1, rec)
	}
	_ = directoryEnd
	return page, nil
}

func modelValidChild(page int64) bool { return page >= 0 && uint64(page) < maximumPortableChildWire }

func assertInternal(t *testing.T, got, want Internal) {
	t.Helper()
	if got.LeftPage != want.LeftPage || len(got.Separators) != len(want.Separators) {
		t.Fatalf("internal mismatch: got %#v want %#v", got, want)
	}
	for i := range got.Separators {
		if got.Separators[i].RightPage != want.Separators[i].RightPage || !bytes.Equal(got.Separators[i].Key, want.Separators[i].Key) {
			t.Fatalf("separator %d mismatch", i)
		}
	}
}

func TestCanonicalBytesAgainstIndependentModel(t *testing.T) {
	cases := []struct {
		width int
		node  Internal
	}{
		{36, Internal{LeftPage: 0}},
		{56, Internal{LeftPage: int64(maximumPortableChildWire - 1), Separators: []Separator{{Key: []byte{}, RightPage: 0}}}},
		{128, Internal{LeftPage: 4, Separators: []Separator{{Key: []byte{0}, RightPage: 7}, {Key: []byte{0, 0}, RightPage: 8}, {Key: []byte{0xff}, RightPage: int64(maximumPortableChildWire - 1)}}}},
		{256, Internal{LeftPage: 2, Separators: []Separator{{Key: []byte("a"), RightPage: 3}, {Key: []byte("b"), RightPage: 4}}}},
	}
	for i, tc := range cases {
		want, wantErr := modelEncode(tc.width, tc.node)
		got, gotErr := Encode(int64(tc.width), tc.node)
		if !errors.Is(gotErr, wantErr) {
			t.Fatalf("case %d encode error %v want %v", i, gotErr, wantErr)
		}
		if gotErr != nil {
			continue
		}
		if !bytes.Equal(got, want) {
			t.Fatalf("case %d physical bytes differ", i)
		}
		decoded, err := Decode(want)
		if err != nil {
			t.Fatal(err)
		}
		assertInternal(t, decoded, tc.node)
	}
}

func TestEncodePrecedenceAndBudget(t *testing.T) {
	if got, err := Encode(35, Internal{LeftPage: -1}); got != nil || !errors.Is(err, ErrInternalWidth) {
		t.Fatalf("width precedence: %v %v", got, err)
	}
	if got, err := Encode(64, Internal{LeftPage: -1}); got != nil || !errors.Is(err, ErrChildPage) {
		t.Fatalf("left child: %v %v", got, err)
	}
	if got, err := Encode(55, Internal{LeftPage: 0, Separators: []Separator{{Key: []byte("z"), RightPage: -1}}}); got != nil || !errors.Is(err, storageslottedpage.ErrPageFull) {
		t.Fatalf("fixed budget before separators: %v %v", got, err)
	}
	if got, err := Encode(128, Internal{LeftPage: 0, Separators: []Separator{{Key: []byte("b"), RightPage: 1}, {Key: []byte("a"), RightPage: -1}}}); got != nil || !errors.Is(err, ErrKeyOrder) {
		t.Fatalf("key order before right child: %v %v", got, err)
	}
	if got, err := Encode(128, Internal{LeftPage: 0, Separators: []Separator{{Key: []byte("a"), RightPage: -1}}}); got != nil || !errors.Is(err, ErrChildPage) {
		t.Fatalf("right child validation: %v %v", got, err)
	}
	if got, err := Encode(56, Internal{LeftPage: 0, Separators: []Separator{{Key: []byte{1}, RightPage: 1}}}); got != nil || !errors.Is(err, storageslottedpage.ErrPageFull) {
		t.Fatalf("key budget: %v %v", got, err)
	}
	if got, err := Encode(128, Internal{LeftPage: int64(maximumPortableChildWire)}); got != nil || !errors.Is(err, ErrChildPage) {
		t.Fatalf("left upper child: %v %v", got, err)
	}
	if got, err := Encode(128, Internal{LeftPage: 0, Separators: []Separator{{Key: []byte("x"), RightPage: int64(maximumPortableChildWire)}}}); got != nil || !errors.Is(err, ErrChildPage) {
		t.Fatalf("right upper child: %v %v", got, err)
	}
}

func TestZeroChildWireRejected(t *testing.T) {
	header := make([]byte, 16)
	copy(header, "DBBI")
	header[4] = 1
	page, err := storageslottedpage.Encode(128, []storageslottedpage.Slot{{Live: true, Data: header}})
	if err != nil {
		t.Fatal(err)
	}
	got, err := Decode(page)
	if got.LeftPage != 0 || got.Separators != nil || !errors.Is(err, ErrChildPage) {
		t.Fatal("zero child wire accepted: expected zero Internal and ErrChildPage")
	}
}

func TestDecodeReadsRightChildFromEntrySlot(t *testing.T) {
	node := Internal{LeftPage: 11, Separators: []Separator{{Key: []byte("pivot"), RightPage: 23}}}
	page, err := Encode(128, node)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Decode(page)
	if err != nil || got.LeftPage != 11 || len(got.Separators) != 1 || got.Separators[0].RightPage != 23 {
		t.Fatalf("wrong right child slot: got %#v, err=%v", got, err)
	}
}

func makeMalformed(t *testing.T, slots []storageslottedpage.Slot) []byte {
	t.Helper()
	page, err := storageslottedpage.Encode(128, slots)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func TestDecodeTypedPrecedenceAndZero(t *testing.T) {
	header := make([]byte, 16)
	copy(header, "DBBI")
	header[4] = 1
	binary.LittleEndian.PutUint64(header[8:], 1)
	badHeader := append([]byte(nil), header...)
	copy(badHeader, "BAD!")
	zeroLeft := append([]byte(nil), header...)
	binary.LittleEndian.PutUint64(zeroLeft[8:], 0)
	tooLargeLeft := append([]byte(nil), header...)
	binary.LittleEndian.PutUint64(tooLargeLeft[8:], maximumPortableChildWire+1)
	badChild, _ := storagekeyvaluerecord.Encode([]byte("a"), []byte{1, 2, 3})
	dupA, _ := storagekeyvaluerecord.Encode([]byte("a"), childWire(2))
	dupB, _ := storagekeyvaluerecord.Encode([]byte("a"), childWire(3))
	zeroRight, _ := storagekeyvaluerecord.Encode([]byte("a"), make([]byte, 8))
	cases := []struct {
		name string
		page []byte
		want error
	}{
		{"width", make([]byte, 35), ErrInternalWidth},
		{"lower codec", make([]byte, 64), storageslottedpage.ErrPageMagic},
		{"missing header", makeMalformed(t, nil), ErrInternalHeader},
		{"removed header", makeMalformed(t, []storageslottedpage.Slot{{Live: false}}), ErrInternalHeader},
		{"header", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: badHeader}}), ErrInternalHeader},
		{"zero left wire", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: zeroLeft}}), ErrChildPage},
		{"large left wire", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: tooLargeLeft}}), ErrChildPage},
		{"tombstone", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: header}, {Live: false}}), ErrInternalSlot},
		{"record error", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: header}, {Live: true, Data: []byte{1}}}), storagekeyvaluerecord.ErrRecordWidth},
		{"wrong child width", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: header}, {Live: true, Data: badChild}}), ErrChildPage},
		{"order before child", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: header}, {Live: true, Data: dupB}, {Live: true, Data: badChild}}), ErrKeyOrder},
		{"zero right wire", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: header}, {Live: true, Data: zeroRight}}), ErrChildPage},
		{"duplicate", makeMalformed(t, []storageslottedpage.Slot{{Live: true, Data: header}, {Live: true, Data: dupA}, {Live: true, Data: dupB}}), ErrKeyOrder},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Decode(tc.page)
			if !errors.Is(err, tc.want) {
				t.Fatalf("error %v want %v", err, tc.want)
			}
			if got.LeftPage != 0 || got.Separators != nil {
				t.Fatalf("refusal returned nonzero node: %#v", got)
			}
		})
	}
}

func childWire(page int64) []byte {
	data := make([]byte, 8)
	if page >= 0 {
		binary.LittleEndian.PutUint64(data, uint64(page)+1)
	}
	return data
}

func TestChildBoundaryLinksAndDetachedKeys(t *testing.T) {
	for _, child := range []int64{0, int64(maximumPortableChildWire - 1)} {
		node := Internal{LeftPage: child, Separators: []Separator{{Key: []byte("k"), RightPage: child}}}
		page, err := Encode(128, node)
		if err != nil {
			t.Fatal(err)
		}
		got, err := Decode(page)
		if err != nil {
			t.Fatal(err)
		}
		assertInternal(t, got, node)
	}
	node := Internal{LeftPage: 2, Separators: []Separator{{Key: []byte("abc"), RightPage: 9}}}
	page, err := Encode(128, node)
	if err != nil {
		t.Fatal(err)
	}
	page[0] ^= 0xff
	if !bytes.Equal(node.Separators[0].Key, []byte("abc")) {
		t.Fatal("Encode changed caller key")
	}
	page, err = Encode(128, node)
	if err != nil {
		t.Fatal(err)
	}
	first, err := Decode(page)
	if err != nil {
		t.Fatal(err)
	}
	first.Separators[0].Key[0] = 'X'
	again, err := Decode(page)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(again.Separators[0].Key, []byte("abc")) {
		t.Fatal("Decode key aliases page bytes")
	}
}

func TestFiniteAndSeededIndependentModel(t *testing.T) {
	for width := 36; width <= 200; width++ {
		max := (width - 36) / 20
		for n := 0; n <= max; n++ {
			separators := make([]Separator, n)
			for i := range separators {
				separators[i] = Separator{Key: []byte{byte(i)}, RightPage: int64(i + 1)}
			}
			node := Internal{LeftPage: 0, Separators: separators}
			want, wantErr := modelEncode(width, node)
			got, gotErr := Encode(int64(width), node)
			if !errors.Is(gotErr, wantErr) || (gotErr == nil && !bytes.Equal(got, want)) {
				t.Fatalf("width=%d count=%d", width, n)
			}
			if gotErr == nil {
				decoded, err := Decode(want)
				if err != nil {
					t.Fatal(err)
				}
				assertInternal(t, decoded, node)
			}
		}
	}
	rng := rand.New(rand.NewSource(1302))
	for i := 0; i < 12000; i++ {
		width := 36 + rng.Intn(1500)
		n := rng.Intn((width-36)/20 + 1)
		separators := make([]Separator, n)
		for j := range separators {
			separators[j] = Separator{Key: []byte{byte(j >> 8), byte(j), byte(rng.Intn(256))}, RightPage: int64(rng.Intn(1 << 20))}
		}
		node := Internal{LeftPage: int64(rng.Intn(1 << 20)), Separators: separators}
		expected, expectedErr := modelEncode(width, node)
		actual, actualErr := Encode(int64(width), node)
		if !errors.Is(actualErr, expectedErr) || (actualErr == nil && !bytes.Equal(actual, expected)) {
			t.Fatalf("seeded case %d", i)
		}
		if actualErr == nil {
			decoded, err := Decode(expected)
			if err != nil {
				t.Fatal(err)
			}
			assertInternal(t, decoded, node)
		}
	}
}

func FuzzInternalMatchesByteModel(f *testing.F) {
	f.Add([]byte{1, 2, 3, 4, 5, 6}, uint16(128))
	f.Add([]byte{}, uint16(36))
	f.Add(bytes.Repeat([]byte{0xff}, 96), uint16(512))
	f.Fuzz(func(t *testing.T, input []byte, raw uint16) {
		if len(input) > 4096 {
			t.Skip()
		}
		width := int(raw)
		if width > 1024 {
			width = 1024
		}
		if width < 36 {
			width = 36 + width%64
		}
		n := len(input) / 2
		if n > (width-36)/20 {
			n = (width - 36) / 20
		}
		if n > 256 {
			n = 256
		}
		sep := make([]Separator, n)
		for i := range sep {
			sep[i] = Separator{Key: []byte{byte(i >> 8), byte(i), input[i*2]}, RightPage: int64(len(input) + i)}
		}
		node := Internal{LeftPage: int64(len(input)), Separators: sep}
		want, werr := modelEncode(width, node)
		got, gerr := Encode(int64(width), node)
		if !errors.Is(gerr, werr) || (gerr == nil && !bytes.Equal(got, want)) {
			t.Fatal("encode differs from independent model")
		}
		if gerr == nil {
			decoded, err := Decode(want)
			if err != nil {
				t.Fatal(err)
			}
			assertInternal(t, decoded, node)
		}
	})
}
