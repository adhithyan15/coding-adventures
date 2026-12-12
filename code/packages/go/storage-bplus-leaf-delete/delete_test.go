package storagebplusleafdelete

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"math/rand"
	"testing"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func mustPage(t *testing.T, width int64, next int64, entries []storagebplusleafpage.Entry) []byte {
	t.Helper()
	page, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
	if err != nil {
		t.Fatal(err)
	}
	return page
}

// vectorDelete is a linear ordered-vector oracle, separate from the product's binary search.
func vectorDelete(entries []storagebplusleafpage.Entry, key []byte) ([]storagebplusleafpage.Entry, bool) {
	for i, entry := range entries {
		comparison := bytes.Compare(entry.Key, key)
		if comparison == 0 {
			remaining := append([]storagebplusleafpage.Entry(nil), entries[:i]...)
			return append(remaining, entries[i+1:]...), true
		}
		if comparison > 0 {
			break
		}
	}
	return nil, false
}

func equalEntries(left, right []storagebplusleafpage.Entry) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if !bytes.Equal(left[index].Key, right[index].Key) || !bytes.Equal(left[index].Value, right[index].Value) {
			return false
		}
	}
	return true
}

func assertDeleteAgainstVector(t *testing.T, width int64, next int64, entries []storagebplusleafpage.Entry, key []byte) {
	t.Helper()
	page := mustPage(t, width, next, entries)
	pageBefore := append([]byte(nil), page...)
	keyBefore := append([]byte(nil), key...)
	modelEntries, wantRemoved := vectorDelete(entries, key)
	got, err := Delete(page, key)
	if err != nil {
		t.Fatalf("Delete(%x) error=%v", key, err)
	}
	if !wantRemoved {
		if got.Removed || got.Image != nil {
			t.Fatalf("miss key=%x returned=%+v, want zero", key, got)
		}
	} else {
		if !got.Removed || len(got.Image) != int(width) {
			t.Fatalf("delete key=%x result=%+v", key, got)
		}
		decoded, decodeErr := storagebplusleafpage.Decode(got.Image)
		if decodeErr != nil || decoded.NextPage != next || !equalEntries(decoded.Entries, modelEntries) {
			t.Fatalf("key=%x decoded=%+v err=%v model=%+v next=%d", key, decoded, decodeErr, modelEntries, next)
		}
		wantBytes, encodeErr := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: next, Entries: modelEntries})
		if encodeErr != nil || !bytes.Equal(got.Image, wantBytes) {
			t.Fatalf("key=%x image differs from ordered-vector encoding err=%v", key, encodeErr)
		}
	}
	if !bytes.Equal(page, pageBefore) || !bytes.Equal(key, keyBefore) {
		t.Fatalf("Delete mutated input for key=%x", key)
	}
}

func TestDeleteFirstMiddleLastAndOnlyEntriesAgainstVector(t *testing.T) {
	entries := []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: []byte("first")},
		{Key: []byte("m"), Value: []byte("middle")},
		{Key: []byte("z"), Value: []byte("last")},
	}
	for _, target := range []string{"a", "m", "z"} {
		t.Run(target, func(t *testing.T) {
			assertDeleteAgainstVector(t, 96, 29, entries, []byte(target))
		})
	}
	assertDeleteAgainstVector(t, 49, 0, []storagebplusleafpage.Entry{{Key: []byte("x"), Value: []byte{}}}, []byte("x"))
}

func TestDeleteMissesAtEveryInsertionRankIncludingArbitrarilyWideKey(t *testing.T) {
	entries := []storagebplusleafpage.Entry{
		{Key: []byte("b"), Value: []byte("2")},
		{Key: []byte("m"), Value: []byte("13")},
		{Key: []byte("z"), Value: []byte("26")},
	}
	for _, key := range [][]byte{[]byte("a"), []byte("c"), []byte("n"), []byte("zz"), bytes.Repeat([]byte{0xff}, 4096)} {
		assertDeleteAgainstVector(t, 256, storagebplusleafpage.NoNextPage, entries, key)
	}
	assertDeleteAgainstVector(t, 36, storagebplusleafpage.NoNextPage, nil, []byte("absent"))
}

func TestDeleteEmptyAndNonASCIIKeysAndValues(t *testing.T) {
	entries := []storagebplusleafpage.Entry{
		{Key: nil, Value: []byte("empty-key")},
		{Key: []byte("a"), Value: nil},
		{Key: []byte{0x80, 0x00, 0xff}, Value: []byte{0x00, 0xfe}},
		{Key: []byte{0xff}, Value: []byte{}},
	}
	for _, key := range [][]byte{nil, {}, {0x80, 0x00, 0xff}, {0xff}} {
		assertDeleteAgainstVector(t, 128, 7, entries, key)
	}
}

func TestDeleteExactWidthAndPaddedPagesKeepWidthAndCanonicalGap(t *testing.T) {
	entry := []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("b")}}
	page := mustPage(t, 50, 0, entry)
	got, err := Delete(page, []byte("a"))
	if err != nil || !got.Removed {
		t.Fatalf("exact-fit deletion=(%+v,%v)", got, err)
	}
	want, _ := hex.DecodeString("444253500100000001000000220000001000000000000000000000000000000000004442424c010000000100000000000000")
	if !bytes.Equal(got.Image, want) {
		t.Fatalf("exact-fit fixture output=%x want=%x", got.Image, want)
	}
	decoded, err := storagebplusleafpage.Decode(got.Image)
	if err != nil || len(decoded.Entries) != 0 || decoded.NextPage != 0 {
		t.Fatalf("empty leaf output=(%+v,%v)", decoded, err)
	}

	padded := mustPage(t, 96, storagebplusleafpage.NoNextPage, entry)
	deleted, err := Delete(padded, []byte("a"))
	if err != nil || !deleted.Removed || len(deleted.Image) != len(padded) {
		t.Fatalf("padded deletion=(%+v,%v)", deleted, err)
	}
	slots, err := storageslottedpage.Decode(deleted.Image)
	if err != nil || len(slots) != 1 {
		t.Fatalf("canonical slotted output slots=%v err=%v", slots, err)
	}
	directoryEnd := 12 + len(slots)*8
	minimumPayload := len(deleted.Image)
	for ordinal := 0; ordinal < len(slots); ordinal++ {
		offset := int(binary.LittleEndian.Uint32(deleted.Image[12+ordinal*8 : 16+ordinal*8]))
		if offset != 0 && offset < minimumPayload {
			minimumPayload = offset
		}
	}
	if !allZeroBytes(deleted.Image[directoryEnd:minimumPayload]) {
		t.Fatal("deletion output has nonzero canonical gap")
	}
}

func allZeroBytes(value []byte) bool {
	for _, item := range value {
		if item != 0 {
			return false
		}
	}
	return true
}

func TestDeletePreservesSuccessorEndpoints(t *testing.T) {
	const maximumLink = int64(9_007_199_254_740_990)
	for _, next := range []int64{storagebplusleafpage.NoNextPage, 0, maximumLink} {
		page := mustPage(t, 64, next, []storagebplusleafpage.Entry{{Key: []byte("x"), Value: []byte{}}})
		got, err := Delete(page, []byte("x"))
		if err != nil || !got.Removed {
			t.Fatalf("next=%d result=(%+v,%v)", next, got, err)
		}
		leaf, err := storagebplusleafpage.Decode(got.Image)
		if err != nil || leaf.NextPage != next {
			t.Fatalf("next=%d decoded=(%+v,%v)", next, leaf, err)
		}
	}
}

func TestDeleteOutputIsDetachedAndAliasedKeyInputIsStable(t *testing.T) {
	entries := []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("1")}, {Key: []byte("z"), Value: []byte("3")}, {Key: []byte{0xd1, 0xe2, 0xf3}, Value: []byte("2")}}
	page := mustPage(t, 96, 31, entries)
	keyAt := bytes.Index(page, []byte{0xd1, 0xe2, 0xf3})
	if keyAt < 0 {
		t.Fatal("fixture key missing in encoded image")
	}
	aliasedKey := page[keyAt : keyAt+3]
	pageBefore := append([]byte(nil), page...)
	keyBefore := append([]byte(nil), aliasedKey...)
	got, err := Delete(page, aliasedKey)
	if err != nil || !got.Removed {
		t.Fatalf("aliased-key deletion=(%+v,%v)", got, err)
	}
	if !bytes.Equal(page, pageBefore) || !bytes.Equal(aliasedKey, keyBefore) {
		t.Fatal("delete changed page or key aliased into page")
	}
	got.Image[0] ^= 0xff
	if !bytes.Equal(page, pageBefore) {
		t.Fatal("result image aliases input page")
	}
}

func TestDeleteDecodesBeforeMissAndPreservesExactCodecErrors(t *testing.T) {
	page := mustPage(t, 64, 1, []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("b")}})
	for _, test := range []struct {
		name string
		page []byte
		want error
	}{
		{"short width", []byte{1}, storagebplusleafpage.ErrLeafWidth},
		{"bad page magic", mutateByte(page, 0, 'X'), storageslottedpage.ErrPageMagic},
		{"nonzero gap", mutateByte(mustPage(t, 96, 1, []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("b")}}), 28, 1), storageslottedpage.ErrPageGap},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Delete(test.page, []byte("missing"))
			if got.Removed || got.Image != nil || !errors.Is(err, test.want) {
				t.Fatalf("malformed miss=(%+v,%v), want zero and %v", got, err, test.want)
			}
		})
	}
}

func mutateByte(page []byte, offset int, value byte) []byte {
	copyOf := append([]byte(nil), page...)
	copyOf[offset] = value
	return copyOf
}

func TestDeleteNeighborMutantWitness(t *testing.T) {
	entries := []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("1")}, {Key: []byte("m"), Value: []byte("2")}, {Key: []byte("z"), Value: []byte("3")}}
	page := mustPage(t, 96, 23, entries)
	result, err := Delete(page, []byte("m"))
	if err != nil || !result.Removed {
		t.Fatalf("neighbor preservation witness setup=(%+v,%v)", result, err)
	}
	leaf, err := storagebplusleafpage.Decode(result.Image)
	want := []storagebplusleafpage.Entry{entries[0], entries[2]}
	if err != nil || !equalEntries(leaf.Entries, want) || leaf.NextPage != 23 {
		t.Fatalf("neighbor preservation witness: leaf=%+v err=%v", leaf, err)
	}
}

func TestDeleteSuccessorMutantWitness(t *testing.T) {
	page := mustPage(t, 64, 23, []storagebplusleafpage.Entry{{Key: []byte("m"), Value: []byte("2")}})
	result, err := Delete(page, []byte("m"))
	leaf, decodeErr := storagebplusleafpage.Decode(result.Image)
	if err != nil || decodeErr != nil || !result.Removed || leaf.NextPage != 23 {
		t.Fatalf("successor preservation witness: result=%+v err=%v decoded=%+v decodeErr=%v", result, err, leaf, decodeErr)
	}
}

func TestSeededVectorDeletes(t *testing.T) {
	rng := rand.New(rand.NewSource(0xDB13E1))
	for trial := 0; trial < 1000; trial++ {
		count := rng.Intn(9)
		entries := make([]storagebplusleafpage.Entry, count)
		for index := range entries {
			entries[index] = storagebplusleafpage.Entry{Key: []byte(fmt.Sprintf("k%02d", index*2)), Value: []byte{byte(rng.Intn(256))}}
		}
		var key []byte
		if count > 0 && rng.Intn(2) == 0 {
			key = append([]byte(nil), entries[rng.Intn(count)].Key...)
		} else {
			key = []byte(fmt.Sprintf("k%02d", rng.Intn(20)*2+1))
		}
		assertDeleteAgainstVector(t, 256, int64(rng.Intn(100)), entries, key)
	}
}

func FuzzDeleteAgainstSortedVector(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 2, 3}, {0x80, 0xff}, {0xff}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, key []byte) {
		if len(key) > 256 {
			t.Skip()
		}
		entries := []storagebplusleafpage.Entry{
			{Key: []byte("a"), Value: []byte("one")},
			{Key: []byte("m"), Value: []byte{}},
			{Key: []byte("z"), Value: []byte("last")},
		}
		assertDeleteAgainstVector(t, 512, 17, entries, key)
	})
}

func TestMaximumPageWidthAndPortableKeyValueLimits(t *testing.T) {
	page := mustPage(t, storagepagelayout.MaxPageBytes, 17, []storagebplusleafpage.Entry{{Key: []byte("x"), Value: bytes.Repeat([]byte{0x5a}, 1024)}})
	result, err := Delete(page, []byte("x"))
	if err != nil || !result.Removed || int64(len(result.Image)) != storagepagelayout.MaxPageBytes {
		t.Fatalf("maximum width deletion=(%d,%v,%v)", len(result.Image), result.Removed, err)
	}
}
