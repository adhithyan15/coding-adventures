package storagebplusinternalinsert

import (
	"bytes"
	"errors"
	"math/rand"
	"testing"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func mustPage(t *testing.T, width int64, node storagebplusinternalpage.Internal) []byte {
	t.Helper()
	page, err := storagebplusinternalpage.Encode(width, node)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func TestInsertBelowEverySeparatorPreservesLeftmost(t *testing.T) {
	before := mustPage(t, 128, storagebplusinternalpage.Internal{LeftPage: 7, Separators: []storagebplusinternalpage.Separator{
		{Key: []byte("m"), RightPage: 11}, {Key: []byte("z"), RightPage: 13},
	}})
	got, err := Insert(before, []byte("a"), 17)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := storagebplusinternalpage.Decode(got)
	if err != nil {
		t.Fatal(err)
	}
	want := storagebplusinternalpage.Internal{LeftPage: 7, Separators: []storagebplusinternalpage.Separator{
		{Key: []byte("a"), RightPage: 17}, {Key: []byte("m"), RightPage: 11}, {Key: []byte("z"), RightPage: 13},
	}}
	if !equalInternal(decoded, want) {
		t.Fatalf("routes differ: got %#v want %#v", decoded, want)
	}
	if bytes.Equal(got, before) {
		t.Fatal("inserted page unexpectedly equals source")
	}
	if beforeDecoded, _ := storagebplusinternalpage.Decode(before); beforeDecoded.LeftPage != 7 {
		t.Fatal("source changed")
	}
}

func TestInsertAfterEverySeparatorAndEmptyKey(t *testing.T) {
	before := mustPage(t, 128, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{
		{Key: []byte{}, RightPage: 1}, {Key: []byte{0x80}, RightPage: 2},
	}})
	got, err := Insert(before, []byte{0xff}, 3)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := storagebplusinternalpage.Decode(got)
	if err != nil {
		t.Fatal(err)
	}
	if len(decoded.Separators) != 3 || !bytes.Equal(decoded.Separators[2].Key, []byte{0xff}) || decoded.Separators[2].RightPage != 3 {
		t.Fatalf("after-last insertion wrong: %#v", decoded)
	}
}

func TestDuplicateSeparatorIsTypedAndPrecedesBadChild(t *testing.T) {
	before := mustPage(t, 128, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("k"), RightPage: 3}}})
	got, err := Insert(before, []byte("k"), -1)
	if !errors.Is(err, ErrDuplicateSeparator) || got != nil {
		t.Fatalf("duplicate was not refused with its typed error: got %x, %v", got, err)
	}
}

func TestInvalidChildUsesCodecError(t *testing.T) {
	before := mustPage(t, 128, storagebplusinternalpage.Internal{LeftPage: 2})
	got, err := Insert(before, []byte("k"), -1)
	if !errors.Is(err, storagebplusinternalpage.ErrChildPage) || got != nil {
		t.Fatalf("got %x, %v", got, err)
	}
	got, err = Insert(before, []byte("a"), 0)
	if err != nil {
		t.Fatal(err)
	}
	zero, err := storagebplusinternalpage.Decode(got)
	if err != nil || zero.Separators[0].RightPage != 0 {
		t.Fatalf("zero child boundary: %#v %v", zero, err)
	}
	maxChild := int64(9_007_199_254_740_990)
	got, err = Insert(before, []byte("k"), maxChild)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := storagebplusinternalpage.Decode(got)
	if err != nil || decoded.Separators[0].RightPage != maxChild {
		t.Fatalf("portable max child: %#v %v", decoded, err)
	}
}

func TestDecodeRefusalPrecedesDuplicateAndSourceIsUnchanged(t *testing.T) {
	bad := []byte("bad")
	original := append([]byte(nil), bad...)
	got, err := Insert(bad, []byte("x"), 4)
	if err == nil || got != nil || !bytes.Equal(bad, original) {
		t.Fatalf("got %x, %v", got, err)
	}
}

func TestCapacityAndDetachedBytes(t *testing.T) {
	before := mustPage(t, 56, storagebplusinternalpage.Internal{LeftPage: 4})
	got, err := Insert(before, []byte("x"), 5)
	if !errors.Is(err, storageslottedpage.ErrPageFull) || got != nil {
		t.Fatalf("capacity: %x %v", got, err)
	}
	before = mustPage(t, 128, storagebplusinternalpage.Internal{LeftPage: 4, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 5}}})
	key := []byte("a")
	got, err = Insert(before, key, 6)
	if err != nil {
		t.Fatal(err)
	}
	key[0] = 'q'
	got[0] ^= 0xff
	decoded, err := storagebplusinternalpage.Decode(before)
	if err != nil || decoded.LeftPage != 4 || len(decoded.Separators) != 1 || string(decoded.Separators[0].Key) != "m" {
		t.Fatalf("input page mutated: %#v %v", decoded, err)
	}
}

func equalInternal(a, b storagebplusinternalpage.Internal) bool {
	if a.LeftPage != b.LeftPage || len(a.Separators) != len(b.Separators) {
		return false
	}
	for i := range a.Separators {
		if a.Separators[i].RightPage != b.Separators[i].RightPage || !bytes.Equal(a.Separators[i].Key, b.Separators[i].Key) {
			return false
		}
	}
	return true
}

func TestMixedInsertHistoryMatchesIndependentRoutes(t *testing.T) {
	const width = int64(512)
	var node storagebplusinternalpage.Internal
	node.LeftPage = 100
	originals := map[byte]int64{40: 140, 10: 110, 70: 170, 20: 120, 60: 160, 30: 130, 50: 150}
	order := []byte{40, 10, 70, 20, 60, 30, 50}
	for step, k := range order {
		var err error
		var page []byte
		if step == 0 {
			page = mustPage(t, width, node)
		} else {
			page, err = storagebplusinternalpage.Encode(width, node)
			if err != nil {
				t.Fatal(err)
			}
		}
		page, err = Insert(page, []byte{k}, originals[k])
		if err != nil {
			t.Fatal(err)
		}
		node.Separators = append(node.Separators, storagebplusinternalpage.Separator{Key: []byte{k}, RightPage: originals[k]})
		sortSeparators(node.Separators)
		decoded, err := storagebplusinternalpage.Decode(page)
		if err != nil || !equalInternal(decoded, node) {
			t.Fatalf("step %d got %#v err=%v want %#v", step, decoded, err, node)
		}
		wantBytes, err := storagebplusinternalpage.Encode(width, node)
		if err != nil || !bytes.Equal(page, wantBytes) {
			t.Fatalf("step %d encoded bytes differ from independent ordered model: %v", step, err)
		}
		for _, query := range [][]byte{{0}, {25}, {45}, {80}, {255}} {
			if route(decoded, query) != route(node, query) {
				t.Fatalf("independent route mismatch at step %d for %v", step, query)
			}
		}
	}
}

func TestTiedRouteInsertionKeepsExistingLeftmost(t *testing.T) {
	page := mustPage(t, 128, storagebplusinternalpage.Internal{LeftPage: 1, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}}})
	updated, err := Insert(page, []byte("a"), 3)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := storagebplusinternalpage.Decode(updated)
	if err != nil {
		t.Fatal(err)
	}
	if decoded.LeftPage != 1 {
		t.Fatalf("leftmost child changed: got %d want 1", decoded.LeftPage)
	}
}

func sortSeparators(rows []storagebplusinternalpage.Separator) {
	for i := 1; i < len(rows); i++ {
		for j := i; j > 0 && bytes.Compare(rows[j-1].Key, rows[j].Key) > 0; j-- {
			rows[j-1], rows[j] = rows[j], rows[j-1]
		}
	}
}

func route(node storagebplusinternalpage.Internal, key []byte) int64 {
	child := node.LeftPage
	for _, separator := range node.Separators {
		if bytes.Compare(key, separator.Key) < 0 {
			break
		}
		child = separator.RightPage
	}
	return child
}

func FuzzInsertMatchesIndependentModel(f *testing.F) {
	for _, seed := range []struct {
		key   []byte
		right int64
	}{{[]byte("a"), 3}, {[]byte("z"), 99}, {[]byte{}, 5}, {[]byte{0xff}, 7}} {
		f.Add(seed.key, seed.right)
	}
	f.Fuzz(func(t *testing.T, key []byte, right int64) {
		if len(key) > 32 {
			t.Skip()
		}
		const width = int64(256)
		base := storagebplusinternalpage.Internal{LeftPage: 11, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 22}, {Key: []byte("t"), RightPage: 33}}}
		page := mustPage(t, width, base)
		var want storagebplusinternalpage.Internal
		duplicate := false
		want.LeftPage = base.LeftPage
		inserted := false
		for _, sep := range base.Separators {
			cmp := bytes.Compare(key, sep.Key)
			if cmp == 0 {
				duplicate = true
			}
			if !duplicate && !inserted && cmp < 0 {
				want.Separators = append(want.Separators, storagebplusinternalpage.Separator{Key: append([]byte(nil), key...), RightPage: right})
				inserted = true
			}
			want.Separators = append(want.Separators, storagebplusinternalpage.Separator{Key: append([]byte(nil), sep.Key...), RightPage: sep.RightPage})
		}
		if !duplicate && !inserted {
			want.Separators = append(want.Separators, storagebplusinternalpage.Separator{Key: append([]byte(nil), key...), RightPage: right})
		}
		got, err := Insert(page, key, right)
		if duplicate {
			if !errors.Is(err, ErrDuplicateSeparator) || got != nil {
				t.Fatalf("duplicate accepted: %x %v", got, err)
			}
			return
		}
		if right < 0 || uint64(right) > 9_007_199_254_740_990 {
			if !errors.Is(err, storagebplusinternalpage.ErrChildPage) || got != nil {
				t.Fatalf("bad child disposition: %x %v", got, err)
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		decoded, err := storagebplusinternalpage.Decode(got)
		if err != nil || !equalInternal(decoded, want) {
			t.Fatalf("model mismatch: got %#v err=%v want %#v", decoded, err, want)
		}
		wantBytes, err := storagebplusinternalpage.Encode(width, want)
		if err != nil || !bytes.Equal(got, wantBytes) {
			t.Fatalf("encoded bytes differ from ordered model: %v", err)
		}
		for n := 0; n < 8; n++ {
			query := []byte{byte(n * 31)}
			if route(decoded, query) != route(want, query) {
				t.Fatal("route mismatch")
			}
		}
	})
}

func TestSeededInsertionsMatchModel(t *testing.T) {
	rng := rand.New(rand.NewSource(91373))
	var keys []byte
	var page []byte
	var model storagebplusinternalpage.Internal
	model.LeftPage = 1000
	page = mustPage(t, 65536, model)
	for i := 0; i < 5000; i++ {
		key := byte(rng.Intn(256))
		if containsByte(keys, key) {
			continue
		}
		keys = append(keys, key)
		right := int64(i + 2000)
		updated, err := Insert(page, []byte{key}, right)
		if err != nil {
			t.Fatal(err)
		}
		model.Separators = append(model.Separators, storagebplusinternalpage.Separator{Key: []byte{key}, RightPage: right})
		sortSeparators(model.Separators)
		decoded, err := storagebplusinternalpage.Decode(updated)
		if err != nil || !equalInternal(decoded, model) {
			t.Fatalf("seeded step %d mismatch: %v", i, err)
		}
		page = updated
	}
}

func containsByte(rows []byte, value byte) bool {
	for _, row := range rows {
		if row == value {
			return true
		}
	}
	return false
}
