package storagebplusleafsplit

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

func modelBoundary(width int, leaf storagebplusleafpage.Leaf, rightPage int64) (int, error) {
	if width < 36 || width > int(storagepagelayout.MaxPageBytes) {
		return 0, storagebplusleafpage.ErrLeafWidth
	}
	if leaf.NextPage != storagebplusleafpage.NoNextPage && (leaf.NextPage < 0 || uint64(leaf.NextPage) >= 9_007_199_254_740_991) {
		return 0, storagebplusleafpage.ErrNextPage
	}
	if rightPage < 0 || uint64(rightPage) >= 9_007_199_254_740_991 || rightPage == leaf.NextPage {
		return 0, ErrSplitLink
	}
	for i := 1; i < len(leaf.Entries); i++ {
		if bytes.Compare(leaf.Entries[i-1].Key, leaf.Entries[i].Key) >= 0 {
			return 0, storagebplusleafpage.ErrKeyOrder
		}
	}
	maxSlots := (width - 36) / 12
	if len(leaf.Entries) <= maxSlots {
		used := 36 + 12*len(leaf.Entries)
		fits := true
		for _, e := range leaf.Entries {
			used += len(e.Key) + len(e.Value)
			if used > width {
				fits = false
				break
			}
		}
		if fits {
			return 0, ErrSplitUnneeded
		}
	}
	best := 0
	bestDiff := int(^uint(0) >> 1)
	for cut := 1; cut < len(leaf.Entries); cut++ {
		leftCount, rightCount := cut, len(leaf.Entries)-cut
		if leftCount > maxSlots || rightCount > maxSlots {
			continue
		}
		leftUsed, rightUsed := 36+12*leftCount, 36+12*rightCount
		for _, e := range leaf.Entries[:cut] {
			leftUsed += len(e.Key) + len(e.Value)
		}
		for _, e := range leaf.Entries[cut:] {
			rightUsed += len(e.Key) + len(e.Value)
		}
		if leftUsed > width || rightUsed > width {
			continue
		}
		diff := leftUsed - rightUsed
		if diff < 0 {
			diff = -diff
		}
		if best == 0 || diff < bestDiff {
			best = cut
			bestDiff = diff
		}
	}
	if best == 0 {
		return 0, ErrNoLeafSplit
	}
	return best, nil
}

func modelPage(width int, leaf storagebplusleafpage.Leaf) []byte {
	page := make([]byte, width)
	copy(page, "DBSP")
	page[4] = 1
	binary.LittleEndian.PutUint32(page[8:12], uint32(len(leaf.Entries)+1))
	payload := width
	put := func(slot int, data []byte) {
		payload -= len(data)
		off := 12 + slot*8
		binary.LittleEndian.PutUint32(page[off:off+4], uint32(payload))
		binary.LittleEndian.PutUint32(page[off+4:off+8], uint32(len(data)))
		copy(page[payload:], data)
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
	return page
}

func assertLeaf(t *testing.T, got, want storagebplusleafpage.Leaf) {
	t.Helper()
	if got.NextPage != want.NextPage || len(got.Entries) != len(want.Entries) {
		t.Fatalf("leaf shape got=%#v want=%#v", got, want)
	}
	for i := range got.Entries {
		if !bytes.Equal(got.Entries[i].Key, want.Entries[i].Key) || !bytes.Equal(got.Entries[i].Value, want.Entries[i].Value) {
			t.Fatalf("entry %d mismatch", i)
		}
	}
}

func isZeroResult(result Result) bool {
	return result.Left == nil && result.Right == nil && result.Separator == nil
}

func checkAgainstModel(t *testing.T, width int, leaf storagebplusleafpage.Leaf, rightPage int64) {
	t.Helper()
	boundary, wantErr := modelBoundary(width, leaf, rightPage)
	got, err := Split(int64(width), leaf, rightPage)
	if !errors.Is(err, wantErr) {
		t.Fatalf("error %v, model %v", err, wantErr)
	}
	if err != nil {
		if !isZeroResult(got) {
			t.Fatalf("refusal returned nonzero result %#v", got)
		}
		return
	}
	left := storagebplusleafpage.Leaf{NextPage: rightPage, Entries: leaf.Entries[:boundary]}
	right := storagebplusleafpage.Leaf{NextPage: leaf.NextPage, Entries: leaf.Entries[boundary:]}
	wantLeft, wantRight := modelPage(width, left), modelPage(width, right)
	if !bytes.Equal(got.Left, wantLeft) || !bytes.Equal(got.Right, wantRight) || !bytes.Equal(got.Separator, right.Entries[0].Key) {
		t.Fatalf("split differs from byte model at boundary %d", boundary)
	}
	decodedLeft, err := storagebplusleafpage.Decode(got.Left)
	if err != nil {
		t.Fatal(err)
	}
	decodedRight, err := storagebplusleafpage.Decode(got.Right)
	if err != nil {
		t.Fatal(err)
	}
	assertLeaf(t, decodedLeft, left)
	assertLeaf(t, decodedRight, right)
}

func TestTiedSplitPrefersSmallerLeft(t *testing.T) {
	leaf := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: bytes.Repeat([]byte{1}, 3)}, {Key: []byte("b"), Value: bytes.Repeat([]byte{2}, 3)}, {Key: []byte("c"), Value: bytes.Repeat([]byte{3}, 3)}}}
	result, err := Split(80, leaf, 7)
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Decode(result.Left)
	if err != nil {
		t.Fatal(err)
	}
	if len(left.Entries) != 1 {
		t.Fatalf("tie chose too many entries on left: %d", len(left.Entries))
	}
	checkAgainstModel(t, 80, leaf, 7)
}

func TestSeparatorIsFirstRightKey(t *testing.T) {
	leaf := storagebplusleafpage.Leaf{NextPage: 19, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("one")}, {Key: []byte("b"), Value: []byte("two")}, {Key: []byte("c"), Value: []byte("three")}}}
	result, err := Split(80, leaf, 8)
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Decode(result.Right)
	if err != nil {
		t.Fatal(err)
	}
	if len(right.Entries) == 0 || !bytes.Equal(result.Separator, right.Entries[0].Key) {
		t.Fatal("separator is not the first right key")
	}
}

func TestExactFitSplitAndLinks(t *testing.T) {
	leaf := storagebplusleafpage.Leaf{NextPage: 4, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: bytes.Repeat([]byte{1}, 15)}, {Key: []byte("b"), Value: bytes.Repeat([]byte{2}, 15)}}}
	checkAgainstModel(t, 64, leaf, 9)
	result, err := Split(64, leaf, 9)
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Decode(result.Left)
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Decode(result.Right)
	if err != nil {
		t.Fatal(err)
	}
	if left.NextPage != 9 || right.NextPage != 4 {
		t.Fatalf("links left=%d right=%d", left.NextPage, right.NextPage)
	}
}

func TestSplitPrecedenceAndRefusals(t *testing.T) {
	if result, err := Split(35, storagebplusleafpage.Leaf{NextPage: -2}, -1); !isZeroResult(result) || !errors.Is(err, storagebplusleafpage.ErrLeafWidth) {
		t.Fatalf("width precedence: %#v %v", result, err)
	}
	if result, err := Split(64, storagebplusleafpage.Leaf{NextPage: -2}, -1); !isZeroResult(result) || !errors.Is(err, storagebplusleafpage.ErrNextPage) {
		t.Fatalf("source link precedence: %#v %v", result, err)
	}
	if result, err := Split(64, storagebplusleafpage.Leaf{NextPage: 8}, 8); !isZeroResult(result) || !errors.Is(err, ErrSplitLink) {
		t.Fatalf("reused next page: %#v %v", result, err)
	}
	if result, err := Split(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage}, 9_007_199_254_740_991); !isZeroResult(result) || !errors.Is(err, ErrSplitLink) {
		t.Fatalf("invalid split page: %#v %v", result, err)
	}
	if result, err := Split(36, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("b")}, {Key: []byte("a")}}}, 1); !isZeroResult(result) || !errors.Is(err, storagebplusleafpage.ErrKeyOrder) {
		t.Fatalf("order before fit: %#v %v", result, err)
	}
	if result, err := Split(128, storagebplusleafpage.Leaf{NextPage: 3, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("x")}}}, 5); !isZeroResult(result) || !errors.Is(err, ErrSplitUnneeded) {
		t.Fatalf("fit leaf: %#v %v", result, err)
	}
	tooBig := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: bytes.Repeat([]byte{1}, 100)}, {Key: []byte("b"), Value: []byte("x")}}}
	if result, err := Split(64, tooBig, 1); !isZeroResult(result) || !errors.Is(err, ErrNoLeafSplit) {
		t.Fatalf("oversized record: %#v %v", result, err)
	}
}

func TestSplitOutputAndInputOwnership(t *testing.T) {
	keyA := []byte("a")
	keyB := []byte("b")
	valueA := []byte("one")
	valueB := []byte("two")
	leaf := storagebplusleafpage.Leaf{NextPage: 12, Entries: []storagebplusleafpage.Entry{{Key: keyA, Value: valueA}, {Key: keyB, Value: valueB}}}
	result, err := Split(64, leaf, 5)
	if err != nil {
		t.Fatal(err)
	}
	leftBefore, rightBefore := append([]byte(nil), result.Left...), append([]byte(nil), result.Right...)
	keyA[0] = 'x'
	keyB[0] = 'y'
	valueA[0] = 'X'
	valueB[0] = 'Y'
	result.Separator[0] = 'Z'
	if !bytes.Equal(result.Left, leftBefore) || !bytes.Equal(result.Right, rightBefore) {
		t.Fatal("split pages alias caller entries")
	}
	result.Left[0] ^= 0xff
	again, err := Split(64, leaf, 5)
	if err != nil {
		t.Fatal(err)
	}
	if bytes.Equal(result.Left, again.Left) {
		t.Fatal("successive outputs alias each other")
	}
}

func TestExhaustiveSmallAndSeededBoundaryOracle(t *testing.T) {
	for width := 48; width <= 120; width++ {
		for n := 0; n <= 8; n++ {
			entries := make([]storagebplusleafpage.Entry, n)
			for i := range entries {
				key := []byte{byte(i)}
				value := bytes.Repeat([]byte{byte(i + 1)}, (i+n)%9)
				entries[i] = storagebplusleafpage.Entry{Key: key, Value: value}
			}
			checkAgainstModel(t, width, storagebplusleafpage.Leaf{NextPage: 3, Entries: entries}, 7)
		}
	}
	rng := rand.New(rand.NewSource(1332))
	for run := 0; run < 8000; run++ {
		width := 48 + rng.Intn(512)
		n := 2 + rng.Intn(40)
		entries := make([]storagebplusleafpage.Entry, n)
		for i := range entries {
			key := []byte{byte(i >> 8), byte(i)}
			value := make([]byte, rng.Intn(25))
			rng.Read(value)
			entries[i] = storagebplusleafpage.Entry{Key: key, Value: value}
		}
		checkAgainstModel(t, width, storagebplusleafpage.Leaf{NextPage: int64(rng.Intn(100)), Entries: entries}, int64(100+rng.Intn(100)))
	}
}

func FuzzSplitMatchesExhaustiveModel(f *testing.F) {
	f.Add([]byte{1, 2, 3, 4, 5, 6}, uint16(80))
	f.Add([]byte{}, uint16(64))
	f.Add(bytes.Repeat([]byte{0xff}, 96), uint16(512))
	f.Fuzz(func(t *testing.T, input []byte, rawWidth uint16) {
		if len(input) > 1024 {
			t.Skip()
		}
		width := int(rawWidth)
		if width < 48 {
			width = 48 + width%64
		}
		if width > 2048 {
			width = 2048
		}
		n := 2 + len(input)%48
		entries := make([]storagebplusleafpage.Entry, n)
		for i := 0; i < n; i++ {
			key := []byte{byte(i >> 8), byte(i)}
			value := []byte{}
			if len(input) > 0 {
				value = make([]byte, int(input[i%len(input)]%32))
				if len(value) > 0 {
					for j := range value {
						value[j] = input[(i+j)%len(input)]
					}
				}
			}
			entries[i] = storagebplusleafpage.Entry{Key: key, Value: value}
		}
		leaf := storagebplusleafpage.Leaf{NextPage: 17, Entries: entries}
		checkAgainstModel(t, width, leaf, 23)
	})
}
