package storagebplusemptyrightleafplan

import (
	"bytes"
	"fmt"
	"reflect"
	"testing"

	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

const pageWidth int64 = 256

type fixture struct {
	parentID, leftID, rightID int64
	ordinal                   int
	catalog                   []byte
	pages                     map[int64][]byte
	children                  []int64
	separators                [][]byte
}

func mustLeaf(t *testing.T, next int64, entries ...storagebplusleafpage.Entry) []byte {
	t.Helper()
	image, err := storagebplusleafpage.Encode(pageWidth, storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
	if err != nil {
		t.Fatal(err)
	}
	return image
}
func mustInternal(t *testing.T, left int64, separators ...storagebplusinternalpage.Separator) []byte {
	t.Helper()
	image, err := storagebplusinternalpage.Encode(pageWidth, storagebplusinternalpage.Internal{LeftPage: left, Separators: separators})
	if err != nil {
		t.Fatal(err)
	}
	return image
}
func makeFixture(t *testing.T, separatorCount, ordinal int) fixture {
	t.Helper()
	if separatorCount < 1 || ordinal < 1 || ordinal > separatorCount {
		t.Fatal("invalid fixture shape")
	}
	f := fixture{parentID: 1, ordinal: ordinal, pages: make(map[int64][]byte), children: make([]int64, separatorCount+1), separators: make([][]byte, separatorCount)}
	f.catalog, _ = storagebplusrootpage.Encode(pageWidth, f.parentID)
	f.pages[0] = f.catalog
	for i := range f.children {
		f.children[i] = int64(i + 2)
	}
	for i := range f.separators {
		f.separators[i] = []byte{byte(0x20 + 16*i)}
	}
	separators := make([]storagebplusinternalpage.Separator, separatorCount)
	for i, key := range f.separators {
		separators[i] = storagebplusinternalpage.Separator{Key: append([]byte(nil), key...), RightPage: f.children[i+1]}
	}
	f.pages[f.parentID] = mustInternal(t, f.children[0], separators...)
	for child, id := range f.children {
		next := storagebplusleafpage.NoNextPage
		if child+1 < len(f.children) {
			next = f.children[child+1]
		}
		if child == ordinal {
			f.pages[id] = mustLeaf(t, next)
			continue
		}
		var key []byte
		if child == 0 {
			key = []byte{f.separators[0][0] - 1}
		} else {
			key = append([]byte(nil), f.separators[child-1]...)
		}
		f.pages[id] = mustLeaf(t, next, storagebplusleafpage.Entry{Key: key, Value: []byte{byte('A' + child)}})
	}
	f.leftID = f.children[ordinal-1]
	f.rightID = f.children[ordinal]
	return f
}
func clonePages(source map[int64][]byte) map[int64][]byte {
	out := make(map[int64][]byte, len(source))
	for id, image := range source {
		out[id] = append([]byte(nil), image...)
	}
	return out
}
func mustDecodeParent(t *testing.T, image []byte) storagebplusinternalpage.Internal {
	t.Helper()
	p, e := storagebplusinternalpage.Decode(image)
	if e != nil {
		t.Fatal(e)
	}
	return p
}
func mustDecodeLeaf(t *testing.T, image []byte) storagebplusleafpage.Leaf {
	t.Helper()
	p, e := storagebplusleafpage.Decode(image)
	if e != nil {
		t.Fatal(e)
	}
	return p
}

// referencePlan computes the expected image pair directly from decoded records,
// independently of Remove's validation and slice construction.
func referencePlan(t *testing.T, f fixture) Result {
	t.Helper()
	parent := mustDecodeParent(t, f.pages[f.parentID])
	left := mustDecodeLeaf(t, f.pages[f.leftID])
	right := mustDecodeLeaf(t, f.pages[f.rightID])
	newLeft, err := storagebplusleafpage.Encode(int64(len(f.pages[f.leftID])), storagebplusleafpage.Leaf{NextPage: right.NextPage, Entries: left.Entries})
	if err != nil {
		t.Fatal(err)
	}
	wantSeparators := make([]storagebplusinternalpage.Separator, 0, len(parent.Separators)-1)
	for i, separator := range parent.Separators {
		if i != f.ordinal-1 {
			wantSeparators = append(wantSeparators, separator)
		}
	}
	newParent, err := storagebplusinternalpage.Encode(int64(len(f.pages[f.parentID])), storagebplusinternalpage.Internal{LeftPage: parent.LeftPage, Separators: wantSeparators})
	if err != nil {
		t.Fatal(err)
	}
	return Result{RetiredPage: f.rightID, Images: []storagewalpreparecommit.PageImage{{PageID: f.leftID, Image: newLeft}, {PageID: f.parentID, Image: newParent}}}
}
func apply(t *testing.T, f fixture, got Result) map[int64][]byte {
	t.Helper()
	pages := clonePages(f.pages)
	if len(got.Images) != 2 {
		t.Fatalf("got %d images", len(got.Images))
	}
	pages[got.Images[0].PageID] = append([]byte(nil), got.Images[0].Image...)
	pages[got.Images[1].PageID] = append([]byte(nil), got.Images[1].Image...)
	delete(pages, got.RetiredPage)
	return pages
}
func assertCompleteTree(t *testing.T, f fixture, pages map[int64][]byte) {
	t.Helper()
	reachable := make(map[int64][]byte, len(pages)-1)
	for id, image := range pages {
		if id != 0 {
			reachable[id] = image
		}
	}
	// This fixture uses catalog page zero and parent page one.
	report, err := storagebplusimagevalidation.Validate(0, pages[0], reachable)
	if err != nil {
		t.Fatalf("reapplied tree refused: %v", err)
	}
	if report.Pages != len(reachable) || report.Leaves != len(f.children)-1 {
		t.Fatalf("report=%+v reachable=%d", report, len(reachable))
	}
	root := mustDecodeParent(t, reachable[f.parentID])
	first := root.LeftPage
	var gotEntries []storagebplusleafpage.Entry
	for first != storagebplusleafpage.NoNextPage {
		leaf := mustDecodeLeaf(t, reachable[first])
		gotEntries = append(gotEntries, leaf.Entries...)
		first = leaf.NextPage
	}
	var wantEntries []storagebplusleafpage.Entry
	for index, id := range f.children {
		if index == f.ordinal { // The selected right leaf is the only empty fixture leaf.
			continue
		}
		wantEntries = append(wantEntries, mustDecodeLeaf(t, f.pages[id]).Entries...)
	}
	if !reflect.DeepEqual(gotEntries, wantEntries) {
		t.Fatalf("leaf chain entries=%+v want %+v", gotEntries, wantEntries)
	}
}

func TestAllAdjacentOrdinalsMatchIndependentImagesAndReapply(t *testing.T) {
	for separatorCount := 1; separatorCount <= 7; separatorCount++ {
		for ordinal := 1; ordinal <= separatorCount; ordinal++ {
			t.Run(fmt.Sprintf("n%d-r%d", separatorCount, ordinal), func(t *testing.T) {
				f := makeFixture(t, separatorCount, ordinal)
				before := clonePages(f.pages)
				got, err := Remove(f.parentID, f.leftID, f.rightID, ordinal, f.pages[f.parentID], f.pages[f.leftID], f.pages[f.rightID])
				if err != nil {
					t.Fatal(err)
				}
				want := referencePlan(t, f)
				if !reflect.DeepEqual(got, want) {
					t.Fatalf("plan=%+v want=%+v", got, want)
				}
				if !reflect.DeepEqual(f.pages, before) {
					t.Fatal("plan changed captured input")
				}
				pages := apply(t, f, got)
				assertCompleteTree(t, f, pages)
			})
		}
	}
}

func TestPortableIDEdgesAndOwnedImages(t *testing.T) {
	maxID := maximumPortablePageID
	parentID, leftID, rightID := maxID-3, maxID-2, maxID-1
	parent := mustInternal(t, leftID, storagebplusinternalpage.Separator{Key: []byte("m"), RightPage: rightID})
	left := mustLeaf(t, rightID, storagebplusleafpage.Entry{Key: []byte("a"), Value: []byte("A")})
	right := mustLeaf(t, storagebplusleafpage.NoNextPage)
	parentBefore, leftBefore, rightBefore := append([]byte(nil), parent...), append([]byte(nil), left...), append([]byte(nil), right...)
	got, err := Remove(parentID, leftID, rightID, 1, parent, left, right)
	if err != nil || got.RetiredPage != rightID || len(got.Images) != 2 {
		t.Fatalf("portable edge=(%+v,%v)", got, err)
	}
	if !bytes.Equal(parent, parentBefore) || !bytes.Equal(left, leftBefore) || !bytes.Equal(right, rightBefore) {
		t.Fatal("success modified input image")
	}
	got.Images[0].Image[0] ^= 0xff
	if !bytes.Equal(left, leftBefore) {
		t.Fatal("left result aliases input")
	}
	got.Images[1].Image[0] ^= 0xff
	if !bytes.Equal(parent, parentBefore) {
		t.Fatal("parent result aliases input")
	}
	for _, bad := range []int64{-1, maximumPortablePageID + 1} {
		if result, err := Remove(bad, leftID, rightID, 1, parent, left, right); err != ErrPageID || !reflect.DeepEqual(result, Result{}) {
			t.Fatalf("bad ID %d=(%+v,%v)", bad, result, err)
		}
	}
}

func TestTypedRefusalPrecedence(t *testing.T) {
	f := makeFixture(t, 3, 2)
	parent, left, right := f.pages[f.parentID], f.pages[f.leftID], f.pages[f.rightID]
	zero := make([]byte, int(pageWidth))
	cases := []struct {
		name                      string
		parentID, leftID, rightID int64
		ordinal                   int
		parent, left, right       []byte
		want                      error
	}{
		{"ID before alias and width", -1, f.leftID, f.rightID, 2, nil, nil, nil, ErrPageID},
		{"alias before width", f.parentID, f.leftID, f.leftID, 2, nil, nil, nil, ErrPageAlias},
		{"width before decode", f.parentID, f.leftID, f.rightID, 2, parent, left[:len(left)-1], right, ErrPageWidth},
		{"parent decode before ordinal", f.parentID, f.leftID, f.rightID, 0, zero, left, right, storageslottedpage.ErrPageMagic},
		{"ordinal before route", f.parentID, f.leftID, f.rightID, 0, parent, left, right, ErrRightOrdinal},
		{"route before leaves", f.parentID, f.leftID + 10, f.rightID, 2, parent, zero, zero, ErrSiblingRoute},
		{"left decode before right", f.parentID, f.leftID, f.rightID, 2, parent, zero, zero, storageslottedpage.ErrPageMagic},
		{"right decoder error after left", f.parentID, f.leftID, f.rightID, 2, parent, left, zero, storageslottedpage.ErrPageMagic},
		{"nonempty before link", f.parentID, f.leftID, f.rightID, 2, parent, left, mustLeaf(t, f.children[3], storagebplusleafpage.Entry{Key: []byte("x"), Value: []byte("X")}), ErrRightNotEmpty},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			result, err := Remove(tc.parentID, tc.leftID, tc.rightID, tc.ordinal, tc.parent, tc.left, tc.right)
			if err != tc.want || !reflect.DeepEqual(result, Result{}) {
				t.Fatalf("got=(%+v,%v) want zero,%v", result, err, tc.want)
			}
		})
	}
}

func TestSiblingRouteLinkAndRangeRefusals(t *testing.T) {
	f := makeFixture(t, 3, 2)
	parent := f.pages[f.parentID]
	cases := []struct {
		name        string
		left, right []byte
		want        error
	}{
		{"wrong left successor", mustLeaf(t, f.children[3], storagebplusleafpage.Entry{Key: f.separators[0], Value: []byte("L")}), f.pages[f.rightID], ErrSiblingLink},
		{"right loops into supplied parent", f.pages[f.leftID], mustLeaf(t, f.parentID), ErrSiblingLink},
		{"right loops into supplied left", f.pages[f.leftID], mustLeaf(t, f.leftID), ErrSiblingLink},
		{"right self link", f.pages[f.leftID], mustLeaf(t, f.rightID), ErrSiblingLink},
		{"upper boundary is exclusive", mustLeaf(t, f.rightID, storagebplusleafpage.Entry{Key: f.separators[1], Value: []byte("U")}), f.pages[f.rightID], ErrSiblingRange},
		{"lower boundary is inclusive but below is not", mustLeaf(t, f.rightID, storagebplusleafpage.Entry{Key: []byte{f.separators[0][0] - 1}, Value: []byte("L")}), f.pages[f.rightID], ErrSiblingRange},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Remove(f.parentID, f.leftID, f.rightID, f.ordinal, parent, tc.left, tc.right)
			if err != tc.want || !reflect.DeepEqual(got, Result{}) {
				t.Fatalf("got=(%+v,%v) want zero,%v", got, err, tc.want)
			}
		})
	}
}

func TestRetainRetiredLeafLinkMutantWitness(t *testing.T) {
	f := makeFixture(t, 3, 2)
	got, err := Remove(f.parentID, f.leftID, f.rightID, f.ordinal, f.pages[f.parentID], f.pages[f.leftID], f.pages[f.rightID])
	if err != nil {
		t.Fatal(err)
	}
	leaf := mustDecodeLeaf(t, got.Images[0].Image)
	if leaf.NextPage != f.children[3] {
		t.Fatalf("left still links to retired page: next=%d retired=%d", leaf.NextPage, f.rightID)
	}
}
func TestWrongSeparatorMutantWitness(t *testing.T) {
	f := makeFixture(t, 3, 2)
	got, err := Remove(f.parentID, f.leftID, f.rightID, f.ordinal, f.pages[f.parentID], f.pages[f.leftID], f.pages[f.rightID])
	if err != nil {
		t.Fatal(err)
	}
	parent := mustDecodeParent(t, got.Images[1].Image)
	want := mustInternal(t, f.children[0], storagebplusinternalpage.Separator{Key: f.separators[0], RightPage: f.children[1]}, storagebplusinternalpage.Separator{Key: f.separators[2], RightPage: f.children[3]})
	if !bytes.Equal(got.Images[1].Image, want) {
		t.Fatal("removed separator differs from selected right edge")
	}
	if len(parent.Separators) != 2 {
		t.Fatalf("remaining separators=%d", len(parent.Separators))
	}
}

func FuzzRemoveEmptyRightLeafAgainstIndependentImageModel(f *testing.F) {
	for _, seed := range [][]byte{{1}, {2}, {3}, {7, 4}, {0xff, 2}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 16 {
			t.Skip()
		}
		count := 1
		ordinal := 1
		if len(input) > 0 {
			count = 1 + int(input[0]%7)
			ordinal = 1 + int(input[0]%byte(count))
		}
		fxt := makeFixture(t, count, ordinal)
		got, err := Remove(fxt.parentID, fxt.leftID, fxt.rightID, ordinal, fxt.pages[fxt.parentID], fxt.pages[fxt.leftID], fxt.pages[fxt.rightID])
		if err != nil {
			t.Fatal(err)
		}
		want := referencePlan(t, fxt)
		if !reflect.DeepEqual(got, want) {
			t.Fatalf("input=%x got=%+v want=%+v", input, got, want)
		}
		assertCompleteTree(t, fxt, apply(t, fxt, got))
	})
}
