package storagebplusleafupsert

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func modelEncode(width int, leaf storagebplusleafpage.Leaf) ([]byte, error) {
	if width < 36 || width > int(storagepagelayout.MaxPageBytes) {
		return nil, storagebplusleafpage.ErrLeafWidth
	}
	if leaf.NextPage != storagebplusleafpage.NoNextPage && (leaf.NextPage < 0 || uint64(leaf.NextPage) >= 9_007_199_254_740_991) {
		return nil, storagebplusleafpage.ErrNextPage
	}
	if len(leaf.Entries) > (width-36)/12 {
		return nil, storageslottedpage.ErrPageFull
	}
	remaining := width - 36 - len(leaf.Entries)*12
	for i, e := range leaf.Entries {
		if i > 0 && bytes.Compare(leaf.Entries[i-1].Key, e.Key) >= 0 {
			return nil, storagebplusleafpage.ErrKeyOrder
		}
		if len(e.Key)+len(e.Value) > remaining {
			return nil, storageslottedpage.ErrPageFull
		}
		remaining -= len(e.Key) + len(e.Value)
	}
	out := make([]byte, width)
	copy(out, "DBSP")
	out[4] = 1
	binary.LittleEndian.PutUint32(out[8:12], uint32(len(leaf.Entries)+1))
	payload := width
	put := func(ordinal int, data []byte) {
		payload -= len(data)
		off := 12 + ordinal*8
		binary.LittleEndian.PutUint32(out[off:off+4], uint32(payload))
		binary.LittleEndian.PutUint32(out[off+4:off+8], uint32(len(data)))
		copy(out[payload:], data)
	}
	header := make([]byte, 16)
	copy(header, "DBBL")
	header[4] = 1
	if leaf.NextPage != storagebplusleafpage.NoNextPage {
		binary.LittleEndian.PutUint64(header[8:], uint64(leaf.NextPage)+1)
	}
	put(0, header)
	for i, e := range leaf.Entries {
		rec := make([]byte, 4+len(e.Key)+len(e.Value))
		binary.LittleEndian.PutUint32(rec, uint32(len(e.Key)))
		copy(rec[4:], e.Key)
		copy(rec[4+len(e.Key):], e.Value)
		put(i+1, rec)
	}
	return out, nil
}

func decode(t *testing.T, page []byte) storagebplusleafpage.Leaf {
	t.Helper()
	leaf, err := storagebplusleafpage.Decode(page)
	if err != nil {
		t.Fatal(err)
	}
	return leaf
}
func compareLeaf(t *testing.T, got, want storagebplusleafpage.Leaf) {
	t.Helper()
	if got.NextPage != want.NextPage || len(got.Entries) != len(want.Entries) {
		t.Fatalf("leaf shape got=%#v want=%#v", got, want)
	}
	for i := range got.Entries {
		if !bytes.Equal(got.Entries[i].Key, want.Entries[i].Key) || !bytes.Equal(got.Entries[i].Value, want.Entries[i].Value) {
			t.Fatalf("entry %d got=%#v want=%#v", i, got.Entries[i], want.Entries[i])
		}
	}
}

func TestUpsertInsertBoundariesAndPrefixes(t *testing.T) {
	base := storagebplusleafpage.Leaf{NextPage: 17, Entries: []storagebplusleafpage.Entry{{Key: []byte("b"), Value: []byte("B")}, {Key: []byte("d"), Value: []byte("D")}}}
	page, err := storagebplusleafpage.Encode(256, base)
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name       string
		key, value []byte
		index      int
	}{{"empty", nil, []byte("E"), 0}, {"before", []byte("a"), []byte("A"), 0}, {"middle", []byte("c"), []byte("C"), 1}, {"after", []byte("z"), []byte("Z"), 2}, {"proper prefix", []byte("b\x00"), []byte("P"), 1}}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			want := storagebplusleafpage.Leaf{NextPage: base.NextPage, Entries: append([]storagebplusleafpage.Entry(nil), base.Entries...)}
			want.Entries = append(want.Entries, storagebplusleafpage.Entry{})
			copy(want.Entries[tc.index+1:], want.Entries[tc.index:])
			want.Entries[tc.index] = storagebplusleafpage.Entry{Key: tc.key, Value: tc.value}
			out, err := Upsert(page, tc.key, tc.value)
			if err != nil {
				t.Fatal(err)
			}
			expected, err := modelEncode(len(page), want)
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(out, expected) {
				t.Fatal("insert bytes differ from independent canonical model")
			}
			compareLeaf(t, decode(t, out), want)
		})
	}
}

func TestUpsertExistingKeyReplacesWithoutDuplicate(t *testing.T) {
	leaf := storagebplusleafpage.Leaf{NextPage: 42, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("old")}, {Key: []byte("b"), Value: []byte("keep")}}}
	page, err := storagebplusleafpage.Encode(128, leaf)
	if err != nil {
		t.Fatal(err)
	}
	out, err := Upsert(page, []byte("a"), []byte("new"))
	if err != nil {
		t.Fatalf("existing key duplicated or refused: %v", err)
	}
	want := storagebplusleafpage.Leaf{NextPage: 42, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("new")}, {Key: []byte("b"), Value: []byte("keep")}}}
	expected, err := modelEncode(len(page), want)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(out, expected) {
		t.Fatal("replacement bytes differ from independent model")
	}
	compareLeaf(t, decode(t, out), want)
}

func TestUpsertExactFitAndOverflow(t *testing.T) {
	blank, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: 9})
	if err != nil {
		t.Fatal(err)
	}
	out, err := Upsert(blank, []byte("key!"), bytes.Repeat([]byte{0x5a}, 12))
	if err != nil {
		t.Fatalf("exact fit refused: %v", err)
	}
	got := decode(t, out)
	if got.NextPage != 9 || len(got.Entries) != 1 {
		t.Fatalf("exact fit result %#v", got)
	}
	if refused, err := Upsert(blank, []byte("key!"), bytes.Repeat([]byte{0x5a}, 13)); refused != nil || !errors.Is(err, storageslottedpage.ErrPageFull) {
		t.Fatalf("overflow: page=%v err=%v", refused, err)
	}
}

func TestUpsertPreservesNextLink(t *testing.T) {
	page, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: 11, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("x")}}})
	if err != nil {
		t.Fatal(err)
	}
	out, err := Upsert(page, []byte("z"), []byte("y"))
	if err != nil {
		t.Fatal(err)
	}
	got, err := storagebplusleafpage.Decode(out)
	if err != nil {
		t.Fatal(err)
	}
	if got.NextPage != 11 {
		t.Fatal("next page link was not preserved")
	}
}

func TestMalformedLeafErrorPrecedesMutation(t *testing.T) {
	bad := make([]byte, 64)
	if out, err := Upsert(bad, []byte("a"), []byte("v")); out != nil || !errors.Is(err, storageslottedpage.ErrPageMagic) {
		t.Fatalf("lower decode refusal: %x %v", out, err)
	}
}

func TestInputAndOutputOwnership(t *testing.T) {
	key := []byte("key")
	value := []byte("value")
	page, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	before := append([]byte(nil), page...)
	out, err := Upsert(page, key, value)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(page, before) {
		t.Fatal("Upsert changed input page")
	}
	key[0] = 'X'
	value[0] = 'Y'
	if !bytes.Equal(page, before) {
		t.Fatal("Upsert changed key/value or page input")
	}
	got := decode(t, out)
	got.Entries[0].Key[0] = 'Q'
	got.Entries[0].Value[0] = 'R'
	again, err := storagebplusleafpage.Decode(out)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(again.Entries[0].Key, []byte("key")) || !bytes.Equal(again.Entries[0].Value, []byte("value")) {
		t.Fatal("output decoded entries are aliased")
	}
}

func TestSeededOrderedMapAndCanonicalByteModel(t *testing.T) {
	rng := rand.New(rand.NewSource(1331))
	for run := 0; run < 10000; run++ {
		width := 256 + rng.Intn(512)
		count := rng.Intn(8)
		base := storagebplusleafpage.Leaf{NextPage: int64(rng.Intn(100))}
		for i := 0; i < count; i++ {
			base.Entries = append(base.Entries, storagebplusleafpage.Entry{Key: []byte{byte(i * 2), byte(i)}, Value: []byte{byte(rng.Intn(256))}})
		}
		page, err := storagebplusleafpage.Encode(int64(width), base)
		if err != nil {
			t.Fatal(err)
		}
		key := []byte{byte(rng.Intn(18)), byte(rng.Intn(256))}
		value := []byte{byte(rng.Intn(256)), byte(rng.Intn(256))}
		want := storagebplusleafpage.Leaf{NextPage: base.NextPage, Entries: append([]storagebplusleafpage.Entry(nil), base.Entries...)}
		index := 0
		for index < len(want.Entries) && bytes.Compare(want.Entries[index].Key, key) < 0 {
			index++
		}
		if index < len(want.Entries) && bytes.Equal(want.Entries[index].Key, key) {
			want.Entries[index].Value = append([]byte(nil), value...)
		} else {
			want.Entries = append(want.Entries, storagebplusleafpage.Entry{})
			copy(want.Entries[index+1:], want.Entries[index:])
			want.Entries[index] = storagebplusleafpage.Entry{Key: append([]byte(nil), key...), Value: append([]byte(nil), value...)}
		}
		expected, modelErr := modelEncode(width, want)
		actual, actualErr := Upsert(page, key, value)
		if !errors.Is(actualErr, modelErr) || (actualErr == nil && !bytes.Equal(actual, expected)) {
			t.Fatalf("seeded run %d err=%v model=%v", run, actualErr, modelErr)
		}
		if actualErr == nil {
			compareLeaf(t, decode(t, actual), want)
		}
	}
}

func FuzzUpsertMatchesOrderedModel(f *testing.F) {
	f.Add([]byte("seed input"), []byte("seed value"), uint16(128))
	f.Add([]byte{}, []byte{}, uint16(64))
	f.Add(bytes.Repeat([]byte{0xff}, 64), []byte{1}, uint16(512))
	f.Fuzz(func(t *testing.T, rawKey, rawValue []byte, rawWidth uint16) {
		if len(rawKey) > 128 || len(rawValue) > 128 {
			t.Skip()
		}
		width := int(rawWidth)
		if width < 256 {
			width = 256 + width%64
		}
		if width > 1024 {
			width = 1024
		}
		base := storagebplusleafpage.Leaf{NextPage: 7}
		for i := byte(0); i < 6; i++ {
			base.Entries = append(base.Entries, storagebplusleafpage.Entry{Key: []byte{i, byte(i + 1)}, Value: []byte{byte(i)}})
		}
		page, err := storagebplusleafpage.Encode(int64(width), base)
		if err != nil {
			t.Fatal(err)
		}
		key := append([]byte(nil), rawKey...)
		value := append([]byte(nil), rawValue...)
		want := storagebplusleafpage.Leaf{NextPage: base.NextPage, Entries: append([]storagebplusleafpage.Entry(nil), base.Entries...)}
		index := 0
		for index < len(want.Entries) && bytes.Compare(want.Entries[index].Key, key) < 0 {
			index++
		}
		if index < len(want.Entries) && bytes.Equal(want.Entries[index].Key, key) {
			want.Entries[index].Value = append([]byte(nil), value...)
		} else {
			want.Entries = append(want.Entries, storagebplusleafpage.Entry{})
			copy(want.Entries[index+1:], want.Entries[index:])
			want.Entries[index] = storagebplusleafpage.Entry{Key: key, Value: value}
		}
		expected, modelErr := modelEncode(width, want)
		actual, actualErr := Upsert(page, key, value)
		if !errors.Is(actualErr, modelErr) || (actualErr == nil && !bytes.Equal(actual, expected)) {
			t.Fatal("upsert differs from independent ordered-map model")
		}
	})
}
