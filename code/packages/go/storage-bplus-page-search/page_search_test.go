package storagebpluspagesearch

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagekeyvaluerecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func linearRoute(node storagebplusinternalpage.Internal, key []byte) int64 {
	return linearChild(node, key).PageID
}

func linearChild(node storagebplusinternalpage.Internal, key []byte) Child {
	child := node.LeftPage
	ordinal := 0
	for _, sep := range node.Separators {
		if bytes.Compare(sep.Key, key) > 0 {
			break
		}
		child = sep.RightPage
		ordinal++
	}
	return Child{Ordinal: ordinal, PageID: child}
}

func linearFind(leaf storagebplusleafpage.Leaf, key []byte) ([]byte, bool) {
	for _, entry := range leaf.Entries {
		cmp := bytes.Compare(entry.Key, key)
		if cmp == 0 {
			return entry.Value, true
		}
		if cmp > 0 {
			return nil, false
		}
	}
	return nil, false
}

func requireRoute(t *testing.T, page []byte, node storagebplusinternalpage.Internal, query []byte) {
	t.Helper()
	copyBefore := append([]byte(nil), page...)
	got, err := Route(page, query)
	want := linearRoute(node, query)
	if err != nil || got != want {
		t.Fatalf("Route(%x): got %d, %v; want %d", query, got, err, want)
	}
	gotChild, err := RouteChild(page, query)
	if err != nil || gotChild != linearChild(node, query) {
		t.Fatalf("RouteChild(%x): got %+v, %v; want %+v", query, gotChild, err, linearChild(node, query))
	}
	if !bytes.Equal(page, copyBefore) {
		t.Fatal("Route modified its input")
	}
}

func TestRouteSeparatorEqualityEntersRightChild(t *testing.T) {
	node := storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("a"), RightPage: 3}, {Key: []byte("c"), RightPage: 4}}}
	page, err := storagebplusinternalpage.Encode(160, node)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Route(page, []byte("a"))
	if err != nil || got != 3 {
		t.Fatalf("separator equality routed left: got %d, %v", got, err)
	}
	child, err := RouteChild(page, []byte("a"))
	if err != nil || child != (Child{Ordinal: 1, PageID: 3}) {
		t.Fatalf("separator equality child: got %+v, %v", child, err)
	}
	for _, query := range [][]byte{[]byte(""), []byte("a"), []byte("b"), []byte("c"), []byte("z")} {
		requireRoute(t, page, node, query)
	}
}

func TestRouteChildOrdinalsUseKeyOrderWithRepeatedPageIDs(t *testing.T) {
	keys := [][]byte{nil, []byte("a"), []byte("ab"), {0xff}}
	seps := make([]storagebplusinternalpage.Separator, len(keys))
	for i, key := range keys {
		seps[i] = storagebplusinternalpage.Separator{Key: key, RightPage: 7}
	}
	node := storagebplusinternalpage.Internal{LeftPage: 7, Separators: seps}
	page, err := storagebplusinternalpage.Encode(256, node)
	if err != nil {
		t.Fatal(err)
	}
	queries := [][]byte{nil, {}, {0}, []byte("a"), []byte("aa"), []byte("ab"), []byte("abc"), {0xff}, {0xff, 0}}
	for _, query := range queries {
		ordinal := 0
		for _, separator := range keys {
			if bytes.Compare(separator, query) <= 0 {
				ordinal++
			}
		}
		got, err := RouteChild(page, query)
		if err != nil || got != (Child{Ordinal: ordinal, PageID: 7}) {
			t.Fatalf("RouteChild(%x): got %+v, %v; ordinal %d", query, got, err, ordinal)
		}
		routed, err := Route(page, query)
		if err != nil || routed != got.PageID {
			t.Fatalf("Route(%x): %d, %v; child %+v", query, routed, err, got)
		}
	}
}

func TestFindDoesNotTreatNextLargerAsHit(t *testing.T) {
	leaf := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("one")}, {Key: []byte("c"), Value: []byte("three")}}}
	page, err := storagebplusleafpage.Encode(160, leaf)
	if err != nil {
		t.Fatal(err)
	}
	value, present, err := Find(page, []byte("b"))
	if err != nil || present || value != nil {
		t.Fatal("next larger leaf key was treated as a hit")
	}
}

func TestFindExactPrefixEmptyAndDetachedValues(t *testing.T) {
	leaf := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
		{Key: []byte{}, Value: []byte{}}, {Key: []byte{0}, Value: []byte("zero")}, {Key: []byte("ab"), Value: []byte("prefix")}, {Key: []byte("abc"), Value: []byte("longer")}, {Key: []byte{0xff}, Value: []byte("last")},
	}}
	page, err := storagebplusleafpage.Encode(256, leaf)
	if err != nil {
		t.Fatal(err)
	}
	pageBefore := append([]byte(nil), page...)
	for _, query := range [][]byte{nil, {}, {0}, {0, 0}, []byte("a"), []byte("ab"), []byte("abc"), []byte("abd"), {0xff}, {0xff, 0xff}} {
		got, present, err := Find(page, query)
		if err != nil {
			t.Fatalf("Find(%x): %v", query, err)
		}
		want, wantPresent := linearFind(leaf, query)
		if present != wantPresent || !bytes.Equal(got, want) {
			t.Fatalf("Find(%x): %x/%v, want %x/%v", query, got, present, want, wantPresent)
		}
		if present && len(want) > 0 {
			got[0] ^= 0xff
			again, againPresent, err := Find(page, query)
			if err != nil || !againPresent || !bytes.Equal(again, want) {
				t.Fatal("Find returned aliased value")
			}
		}
	}
	value, present, err := Find(page, nil)
	if err != nil || !present || value != nil {
		t.Fatalf("empty stored value distinction: %v %v %v", value, present, err)
	}
	if !bytes.Equal(page, pageBefore) {
		t.Fatal("Find modified its input page")
	}
}

func TestFullPageDecodePrecedesSearch(t *testing.T) {
	internalHeader := make([]byte, 16)
	copy(internalHeader, "DBBI")
	internalHeader[4] = 1
	binary.LittleEndian.PutUint64(internalHeader[8:], 1)
	first, _ := storagekeyvaluerecord.Encode([]byte("a"), childValue(2))
	badOrder, _ := storagekeyvaluerecord.Encode([]byte("a"), childValue(3))
	internal, err := storageslottedpage.Encode(160, []storageslottedpage.Slot{{Live: true, Data: internalHeader}, {Live: true, Data: first}, {Live: true, Data: badOrder}})
	if err != nil {
		t.Fatal(err)
	}
	if got, err := Route(internal, []byte{}); got != 0 || !errors.Is(err, storagebplusinternalpage.ErrKeyOrder) {
		t.Fatalf("Route did not validate later malformed separator: %d, %v", got, err)
	}
	if got, err := RouteChild(internal, []byte{}); got != (Child{}) || !errors.Is(err, storagebplusinternalpage.ErrKeyOrder) {
		t.Fatalf("RouteChild did not validate later malformed separator: %+v, %v", got, err)
	}

	leafHeader := make([]byte, 16)
	copy(leafHeader, "DBBL")
	leafHeader[4] = 1
	recordA, _ := storagekeyvaluerecord.Encode([]byte("a"), []byte("hit"))
	recordBad, _ := storagekeyvaluerecord.Encode([]byte("a"), []byte("duplicate"))
	leaf, err := storageslottedpage.Encode(160, []storageslottedpage.Slot{{Live: true, Data: leafHeader}, {Live: true, Data: recordA}, {Live: true, Data: recordBad}})
	if err != nil {
		t.Fatal(err)
	}
	if value, present, err := Find(leaf, []byte("a")); value != nil || present || !errors.Is(err, storagebplusleafpage.ErrKeyOrder) {
		t.Fatalf("Find did not validate later malformed entry: %x %v %v", value, present, err)
	}
}

func childValue(page int64) []byte {
	out := make([]byte, 8)
	binary.LittleEndian.PutUint64(out, uint64(page)+1)
	return out
}

func TestTypedRefusalsAndZeroResults(t *testing.T) {
	if child, err := Route([]byte{1}, nil); child != 0 || !errors.Is(err, storagebplusinternalpage.ErrInternalWidth) {
		t.Fatalf("route refusal: %d %v", child, err)
	}
	if child, err := RouteChild([]byte{1}, nil); child != (Child{}) || !errors.Is(err, storagebplusinternalpage.ErrInternalWidth) {
		t.Fatalf("route-child refusal: %+v %v", child, err)
	}
	if value, present, err := Find([]byte{1}, nil); value != nil || present || !errors.Is(err, storagebplusleafpage.ErrLeafWidth) {
		t.Fatalf("find refusal: %x %v %v", value, present, err)
	}
	badHeader := make([]byte, 16)
	copy(badHeader, "NOPE")
	badHeader[4] = 1
	bad, err := storageslottedpage.Encode(64, []storageslottedpage.Slot{{Live: true, Data: badHeader}})
	if err != nil {
		t.Fatal(err)
	}
	if child, err := Route(bad, nil); child != 0 || !errors.Is(err, storagebplusinternalpage.ErrInternalHeader) {
		t.Fatalf("typed route error: %d %v", child, err)
	}
	if child, err := RouteChild(bad, nil); child != (Child{}) || !errors.Is(err, storagebplusinternalpage.ErrInternalHeader) {
		t.Fatalf("typed route-child error: %+v %v", child, err)
	}
}

func TestFiniteAndSeededLinearModels(t *testing.T) {
	keys := [][]byte{{}, {0}, {0, 0}, {1}, []byte("a"), []byte("ab"), []byte("abc"), []byte("b"), {0xff}}
	queries := [][]byte{{}, {0}, {0, 0}, {0, 1}, {1}, []byte("a"), []byte("aa"), []byte("ab"), []byte("abd"), []byte("z"), {0xff}, {0xff, 0}}
	for n := 0; n <= len(keys); n++ {
		seps := make([]storagebplusinternalpage.Separator, n)
		entries := make([]storagebplusleafpage.Entry, n)
		for i := 0; i < n; i++ {
			seps[i] = storagebplusinternalpage.Separator{Key: keys[i], RightPage: int64(i + 1)}
			entries[i] = storagebplusleafpage.Entry{Key: keys[i], Value: []byte{byte(i)}}
		}
		node := storagebplusinternalpage.Internal{LeftPage: 0, Separators: seps}
		ip, err := storagebplusinternalpage.Encode(512, node)
		if err != nil {
			t.Fatal(err)
		}
		leaf := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: entries}
		lp, err := storagebplusleafpage.Encode(512, leaf)
		if err != nil {
			t.Fatal(err)
		}
		for _, q := range queries {
			requireRoute(t, ip, node, q)
			got, present, err := Find(lp, q)
			want, wantPresent := linearFind(leaf, q)
			if err != nil || present != wantPresent || !bytes.Equal(got, want) {
				t.Fatalf("finite Find n=%d key=%x", n, q)
			}
		}
	}
	rng := rand.New(rand.NewSource(1303))
	for run := 0; run < 12000; run++ {
		n := rng.Intn(24)
		seps := make([]storagebplusinternalpage.Separator, n)
		entries := make([]storagebplusleafpage.Entry, n)
		for i := 0; i < n; i++ {
			key := []byte{byte(i >> 8), byte(i), byte(rng.Intn(256))}
			seps[i] = storagebplusinternalpage.Separator{Key: key, RightPage: int64(i + 1)}
			entries[i] = storagebplusleafpage.Entry{Key: key, Value: []byte{byte(i), byte(rng.Intn(256))}}
		}
		node := storagebplusinternalpage.Internal{LeftPage: 0, Separators: seps}
		ip, err := storagebplusinternalpage.Encode(2048, node)
		if err != nil {
			t.Fatal(err)
		}
		leaf := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: entries}
		lp, err := storagebplusleafpage.Encode(2048, leaf)
		if err != nil {
			t.Fatal(err)
		}
		q := []byte{byte(rng.Intn(24) >> 8), byte(rng.Intn(256)), byte(rng.Intn(256))}
		route, err := Route(ip, q)
		if err != nil || route != linearRoute(node, q) {
			t.Fatalf("seeded route %d", run)
		}
		child, err := RouteChild(ip, q)
		if err != nil || child != linearChild(node, q) {
			t.Fatalf("seeded route child %d", run)
		}
		value, present, err := Find(lp, q)
		want, wantPresent := linearFind(leaf, q)
		if err != nil || present != wantPresent || !bytes.Equal(value, want) {
			t.Fatalf("seeded find %d", run)
		}
	}
}

func FuzzSearchMatchesLinearModel(f *testing.F) {
	f.Add([]byte{1, 2, 3, 4, 5, 6}, []byte{2, 3})
	f.Add([]byte{}, []byte{})
	f.Add(bytes.Repeat([]byte{0xff}, 64), []byte{0xff})
	f.Fuzz(func(t *testing.T, input, query []byte) {
		if len(input) > 2048 || len(query) > 64 {
			t.Skip()
		}
		n := len(input) / 2
		if n > 32 {
			n = 32
		}
		seps := make([]storagebplusinternalpage.Separator, n)
		entries := make([]storagebplusleafpage.Entry, n)
		for i := 0; i < n; i++ {
			key := []byte{byte(i >> 8), byte(i), input[2*i]}
			value := []byte{input[2*i+1]}
			seps[i] = storagebplusinternalpage.Separator{Key: key, RightPage: int64(i + 1)}
			entries[i] = storagebplusleafpage.Entry{Key: key, Value: value}
		}
		node := storagebplusinternalpage.Internal{LeftPage: 0, Separators: seps}
		ip, err := storagebplusinternalpage.Encode(2048, node)
		if err != nil {
			t.Fatal(err)
		}
		leaf := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: entries}
		lp, err := storagebplusleafpage.Encode(2048, leaf)
		if err != nil {
			t.Fatal(err)
		}
		gotRoute, err := Route(ip, query)
		if err != nil || gotRoute != linearRoute(node, query) {
			t.Fatal("route differs from linear model")
		}
		gotChild, err := RouteChild(ip, query)
		if err != nil || gotChild != linearChild(node, query) {
			t.Fatal("route child differs from linear model")
		}
		got, present, err := Find(lp, query)
		want, wantPresent := linearFind(leaf, query)
		if err != nil || present != wantPresent || !bytes.Equal(got, want) {
			t.Fatal("find differs from linear model")
		}
	})
}
