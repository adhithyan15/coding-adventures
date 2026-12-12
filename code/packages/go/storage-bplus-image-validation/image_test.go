package storagebplusimagevalidation

import (
	"bytes"
	"errors"
	"fmt"
	"math/rand"
	"reflect"
	"testing"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const imageWidth int64 = 512

type imageTree struct {
	catalogID int64
	catalog   []byte
	pages     map[int64][]byte
	report    Report
}

func mustRoot(t *testing.T, rootID int64) []byte {
	t.Helper()
	page, err := storagebplusrootpage.Encode(imageWidth, rootID)
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func mustLeafPage(t *testing.T, next int64, entries ...storagebplusleafpage.Entry) []byte {
	t.Helper()
	page, err := storagebplusleafpage.Encode(imageWidth, storagebplusleafpage.Leaf{NextPage: next, Entries: entries})
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func mustInternalPage(t *testing.T, node storagebplusinternalpage.Internal) []byte {
	t.Helper()
	page, err := storagebplusinternalpage.Encode(imageWidth, node)
	if err != nil {
		t.Fatal(err)
	}
	return page
}
func leafEntry(key string) storagebplusleafpage.Entry {
	return storagebplusleafpage.Entry{Key: []byte(key), Value: []byte("v:" + key)}
}
func cloneTree(tree imageTree) imageTree {
	out := imageTree{catalogID: tree.catalogID, catalog: append([]byte(nil), tree.catalog...), pages: make(map[int64][]byte, len(tree.pages)), report: tree.report}
	for id, page := range tree.pages {
		out.pages[id] = append([]byte(nil), page...)
	}
	return out
}
func validSmallTree(t *testing.T) imageTree {
	t.Helper()
	pages := map[int64][]byte{
		0: mustLeafPage(t, 1, leafEntry("a")),
		1: mustLeafPage(t, 4, leafEntry("b")),
		4: mustLeafPage(t, storagebplusleafpage.NoNextPage, leafEntry("d")),
		2: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte("b"), RightPage: 1}, {Key: []byte("d"), RightPage: 4}}}),
	}
	return imageTree{catalogID: 10, catalog: mustRoot(t, 2), pages: pages, report: Report{RootID: 2, Height: 2, Pages: 4, Leaves: 3}}
}
func assertValidation(t *testing.T, tree imageTree, expected Report, wantErr error) {
	t.Helper()
	before := cloneTree(tree)
	got, err := Validate(tree.catalogID, tree.catalog, tree.pages)
	if !errors.Is(err, wantErr) || got != expected {
		t.Fatalf("Validate()=(%+v,%v) want=(%+v,%v)", got, err, expected, wantErr)
	}
	if !bytes.Equal(tree.catalog, before.catalog) || !reflect.DeepEqual(tree.pages, before.pages) {
		t.Fatal("Validate mutated a caller-owned catalog or tree page")
	}
}

func TestCompleteTreeAgainstIndependentShapeModel(t *testing.T) {
	// The model knows each generated tree has one root plus n ordered leaves at depth two.
	for leafCount := 1; leafCount <= 12; leafCount++ {
		t.Run(fmt.Sprint(leafCount), func(t *testing.T) {
			pages := make(map[int64][]byte, leafCount+1)
			for i := 0; i < leafCount; i++ {
				next := storagebplusleafpage.NoNextPage
				if i+1 < leafCount {
					next = int64(i + 1)
				}
				pages[int64(i)] = mustLeafPage(t, next, leafEntry(string(rune('a'+i))))
			}
			rootID := int64(leafCount)
			var expected Report
			if leafCount == 1 {
				expected = Report{RootID: 0, Height: 1, Pages: 1, Leaves: 1}
				returnTree := imageTree{catalogID: rootID + 10, catalog: mustRoot(t, 0), pages: map[int64][]byte{0: pages[0]}}
				assertValidation(t, returnTree, expected, nil)
				return
			}
			separators := make([]storagebplusinternalpage.Separator, leafCount-1)
			for i := 1; i < leafCount; i++ {
				separators[i-1] = storagebplusinternalpage.Separator{Key: []byte(string(rune('a' + i))), RightPage: int64(i)}
			}
			pages[rootID] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: separators})
			expected = Report{RootID: rootID, Height: 2, Pages: leafCount + 1, Leaves: leafCount}
			tree := imageTree{catalogID: rootID + 10, catalog: mustRoot(t, rootID), pages: pages}
			assertValidation(t, tree, expected, nil)
		})
	}
}

func TestUnaryInternalChainAndNonzeroCatalogIdentity(t *testing.T) {
	pages := map[int64][]byte{
		6: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 9}),
		9: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0}),
		0: mustLeafPage(t, storagebplusleafpage.NoNextPage, leafEntry("k")),
	}
	tree := imageTree{catalogID: 40, catalog: mustRoot(t, 6), pages: pages, report: Report{RootID: 6, Height: 3, Pages: 3, Leaves: 1}}
	assertValidation(t, tree, tree.report, nil)
}

func TestCatalogFirstVacancyAndPortableIdentityOrder(t *testing.T) {
	bad := make([]byte, 31)
	if got, err := Validate(-1, bad, nil); !errors.Is(err, storagebplusrootpage.ErrRootWidth) || got != (Report{}) {
		t.Fatalf("catalog decode did not precede IDs: %+v %v", got, err)
	}
	blank := make([]byte, imageWidth)
	if got, err := Validate(0, blank, nil); err != nil || got != (Report{}) {
		t.Fatalf("empty vacant catalog: %+v %v", got, err)
	}
	if got, err := Validate(0, blank, map[int64][]byte{0: make([]byte, imageWidth)}); !errors.Is(err, ErrUnreachablePage) || got != (Report{}) {
		t.Fatalf("vacant catalog with page: %+v %v", got, err)
	}
	if got, err := Validate(-1, blank, nil); !errors.Is(err, ErrTreePageID) || got != (Report{}) {
		t.Fatalf("invalid catalog identity: %+v %v", got, err)
	}
}

func TestMalformedTreesHaveStableRefusals(t *testing.T) {
	t.Run("root aliases catalog", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.catalogID = tree.report.RootID
		assertValidation(t, tree, Report{}, ErrTreeAlias)
	})
	t.Run("shared child alias", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[tree.report.RootID] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte("b"), RightPage: 0}}})
		assertValidation(t, tree, Report{}, ErrTreeAlias)
	})
	t.Run("catalog alias before missing child", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages = map[int64][]byte{tree.report.RootID: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: tree.catalogID})}
		assertValidation(t, tree, Report{}, ErrTreeAlias)
	})
	t.Run("missing child", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[tree.report.RootID] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 77})
		assertValidation(t, tree, Report{}, ErrTreeMissing)
	})
	t.Run("width precedes slotted decode", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[tree.report.RootID] = []byte("bad")
		assertValidation(t, tree, Report{}, ErrTreeWidth)
	})
	t.Run("unknown node kind", func(t *testing.T) {
		tree := validSmallTree(t)
		bad, err := storageslottedpage.Encode(imageWidth, []storageslottedpage.Slot{{Live: true, Data: []byte("DBZZ")}})
		if err != nil {
			t.Fatal(err)
		}
		tree.pages[tree.report.RootID] = bad
		assertValidation(t, tree, Report{}, storagebpluspointtraversal.ErrNodeKind)
	})
	t.Run("missing node header", func(t *testing.T) {
		tree := imageTree{catalogID: 10, catalog: mustRoot(t, 0), pages: map[int64][]byte{}}
		bad, err := storageslottedpage.Encode(imageWidth, nil)
		if err != nil {
			t.Fatal(err)
		}
		tree.pages[0] = bad
		assertValidation(t, tree, Report{}, storagebpluspointtraversal.ErrNodeKind)
	})
	t.Run("slotted error preserved", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[tree.report.RootID][0] = 'X'
		assertValidation(t, tree, Report{}, storageslottedpage.ErrPageMagic)
	})
	t.Run("leaf codec error preserved", func(t *testing.T) {
		tree := imageTree{catalogID: 10, catalog: mustRoot(t, 0), pages: map[int64][]byte{}}
		bad, err := storageslottedpage.Encode(imageWidth, []storageslottedpage.Slot{{Live: true, Data: []byte("DBBL")}})
		if err != nil {
			t.Fatal(err)
		}
		tree.pages[0] = bad
		assertValidation(t, tree, Report{}, storagebplusleafpage.ErrLeafHeader)
	})
	t.Run("internal error preserved", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[tree.report.RootID] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0})
		tree.pages[tree.report.RootID][20] = 1
		assertValidation(t, tree, Report{}, storageslottedpage.ErrPageGap)
	})
	t.Run("internal codec error preserved", func(t *testing.T) {
		tree := imageTree{catalogID: 10, catalog: mustRoot(t, 0), pages: map[int64][]byte{}}
		bad, err := storageslottedpage.Encode(imageWidth, []storageslottedpage.Slot{{Live: true, Data: []byte{'D', 'B', 'B', 'I', 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}}})
		if err != nil {
			t.Fatal(err)
		}
		tree.pages[0] = bad
		assertValidation(t, tree, Report{}, storagebplusinternalpage.ErrInternalHeader)
	})
	t.Run("internal child ID codec error preserved", func(t *testing.T) {
		tree := imageTree{catalogID: 10, catalog: mustRoot(t, 0), pages: map[int64][]byte{}}
		bad := mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0})
		for i := len(bad) - 8; i < len(bad); i++ {
			bad[i] = 0
		}
		tree.pages[0] = bad
		assertValidation(t, tree, Report{}, storagebplusinternalpage.ErrChildPage)
	})
	t.Run("separator inherited range", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[tree.report.RootID] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 5, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 6}}})
		tree.pages[5] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte("z"), RightPage: 1}}})
		tree.pages[6] = mustLeafPage(t, storagebplusleafpage.NoNextPage)
		delete(tree.pages, 0)
		delete(tree.pages, 1)
		assertValidation(t, tree, Report{}, ErrTreeRange)
	})
	t.Run("leaf key range", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[0] = mustLeafPage(t, 1, leafEntry("b"))
		assertValidation(t, tree, Report{}, ErrTreeRange)
	})
	t.Run("lower bound is inclusive", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[1] = mustLeafPage(t, 4, leafEntry("a"))
		assertValidation(t, tree, Report{}, ErrTreeRange)
	})
	t.Run("unequal depth before chain check", func(t *testing.T) {
		pages := map[int64][]byte{
			0: mustLeafPage(t, 2, leafEntry("a")),
			1: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 2}),
			2: mustLeafPage(t, storagebplusleafpage.NoNextPage, leafEntry("z")),
			3: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 1}}}),
		}
		tree := imageTree{catalogID: 20, catalog: mustRoot(t, 3), pages: pages}
		assertValidation(t, tree, Report{}, ErrUnequalLeafDepth)
	})
	t.Run("broken link", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[0] = mustLeafPage(t, storagebplusleafpage.NoNextPage, leafEntry("a"))
		assertValidation(t, tree, Report{}, ErrTreeLeafLink)
	})
	t.Run("unreachable page", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[99] = mustLeafPage(t, storagebplusleafpage.NoNextPage)
		assertValidation(t, tree, Report{}, ErrUnreachablePage)
	})
	t.Run("invalid extra page identity", func(t *testing.T) {
		tree := validSmallTree(t)
		tree.pages[int64(maxPageID+1)] = nil
		assertValidation(t, tree, Report{}, ErrUnreachablePage)
	})
	t.Run("depth before missing child", func(t *testing.T) {
		pages := make(map[int64][]byte, maxTreePages)
		for id := int64(1); id <= maxTreePages; id++ {
			pages[id] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: id + 1})
		}
		pages[99] = mustLeafPage(t, storagebplusleafpage.NoNextPage)
		tree := imageTree{catalogID: 100, catalog: mustRoot(t, 1), pages: pages}
		assertValidation(t, tree, Report{}, ErrTreeDepth)
	})
}

func TestFinalLeafMustTerminate(t *testing.T) {
	tree := imageTree{catalogID: 10, catalog: mustRoot(t, 0), pages: map[int64][]byte{0: mustLeafPage(t, 1, leafEntry("a"))}}
	assertValidation(t, tree, Report{}, ErrTreeLeafLink)
}

func TestCycleIsReportedAsPageAlias(t *testing.T) {
	rootID := int64(4)
	tree := imageTree{
		catalogID: 40,
		catalog:   mustRoot(t, rootID),
		pages:     map[int64][]byte{rootID: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: rootID})},
	}
	assertValidation(t, tree, Report{}, ErrTreeAlias)
}

func TestDepthLimitAcceptsSixtyFourPagesAndRefusesTheNext(t *testing.T) {
	pages := make(map[int64][]byte, 64)
	for id := int64(1); id < maxTreePages; id++ {
		pages[id] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: id + 1})
	}
	pages[maxTreePages] = mustLeafPage(t, storagebplusleafpage.NoNextPage)
	assertValidation(t, imageTree{catalogID: 100, catalog: mustRoot(t, 1), pages: pages}, Report{RootID: 1, Height: maxTreePages, Pages: maxTreePages, Leaves: 1}, nil)
	pages[maxTreePages] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: maxTreePages + 1})
	pages[maxTreePages+1] = mustLeafPage(t, storagebplusleafpage.NoNextPage)
	assertValidation(t, imageTree{catalogID: 100, catalog: mustRoot(t, 1), pages: pages}, Report{}, ErrTreeDepth)
}

func TestGeneratedTreesAgainstSortedMapModel(t *testing.T) {
	rng := rand.New(rand.NewSource(131301))
	for trial := 0; trial < 256; trial++ {
		count := 2 + rng.Intn(11)
		pages := make(map[int64][]byte, count+1)
		model := make([]string, count)
		separators := make([]storagebplusinternalpage.Separator, count-1)
		for i := 0; i < count; i++ {
			key := fmt.Sprintf("k%02d", i)
			model[i] = key
			next := storagebplusleafpage.NoNextPage
			if i+1 < count {
				next = int64(i + 1)
			}
			pages[int64(i)] = mustLeafPage(t, next, leafEntry(key))
			if i > 0 {
				separators[i-1] = storagebplusinternalpage.Separator{Key: []byte(key), RightPage: int64(i)}
			}
		}
		root := int64(count)
		pages[root] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: separators})
		got, err := Validate(root+20, mustRoot(t, root), pages)
		if err != nil {
			t.Fatalf("trial=%d model=%v: %v", trial, model, err)
		}
		if got != (Report{RootID: root, Height: 2, Pages: count + 1, Leaves: count}) {
			t.Fatalf("trial=%d got=%+v model=%v", trial, got, model)
		}
	}
}

func TestSharedChildMutantWitness(t *testing.T) {
	tree := validSmallTree(t)
	tree.pages[tree.report.RootID] = mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte("b"), RightPage: 0}}})
	got, err := Validate(tree.catalogID, tree.catalog, tree.pages)
	if got != (Report{}) || !errors.Is(err, ErrTreeAlias) {
		t.Fatalf("shared child alias witness: report=%+v err=%v", got, err)
	}
}
func TestBrokenLeafLinkMutantWitness(t *testing.T) {
	tree := validSmallTree(t)
	tree.pages[0] = mustLeafPage(t, storagebplusleafpage.NoNextPage, leafEntry("a"))
	got, err := Validate(tree.catalogID, tree.catalog, tree.pages)
	if got != (Report{}) || !errors.Is(err, ErrTreeLeafLink) {
		t.Fatalf("broken leaf link witness: report=%+v err=%v", got, err)
	}
}

func FuzzValidateGeneratedImage(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1}, {2, 3}, {0xff, 0x10, 0x80, 0x22}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			t.Skip()
		}
		leafCount := 1 + len(input)%12
		pages := make(map[int64][]byte, leafCount+1)
		separators := make([]storagebplusinternalpage.Separator, leafCount-1)
		keys := make([]string, leafCount)
		for i := range keys {
			keys[i] = fmt.Sprintf("k%02d", i)
			next := storagebplusleafpage.NoNextPage
			if i+1 < leafCount {
				next = int64(i + 1)
			}
			value := []byte{byte(i)}
			if len(input) > 0 {
				value = []byte{input[i%len(input)]}
			}
			page, err := storagebplusleafpage.Encode(imageWidth, storagebplusleafpage.Leaf{NextPage: next, Entries: []storagebplusleafpage.Entry{{Key: []byte(keys[i]), Value: value}}})
			if err != nil {
				t.Fatal(err)
			}
			pages[int64(i)] = page
			if i > 0 {
				separators[i-1] = storagebplusinternalpage.Separator{Key: []byte(keys[i]), RightPage: int64(i)}
			}
		}
		rootID := int64(leafCount)
		var want Report
		if leafCount == 1 {
			rootID = 0
			want = Report{RootID: 0, Height: 1, Pages: 1, Leaves: 1}
		} else {
			root, err := storagebplusinternalpage.Encode(imageWidth, storagebplusinternalpage.Internal{LeftPage: 0, Separators: separators})
			if err != nil {
				t.Fatal(err)
			}
			pages[rootID] = root
			want = Report{RootID: rootID, Height: 2, Pages: leafCount + 1, Leaves: leafCount}
		}
		catalog, err := storagebplusrootpage.Encode(imageWidth, rootID)
		if err != nil {
			t.Fatal(err)
		}
		got, err := Validate(rootID+100, catalog, pages)
		if err != nil || got != want {
			t.Fatalf("input=%x got=%+v err=%v want=%+v", input, got, err, want)
		}
		readerResult, readerErr := ValidateReachable(rootID+100, catalog, func(id int64) ([]byte, error) {
			page, ok := pages[id]
			if !ok {
				return nil, ErrTreeMissing
			}
			return page, nil
		})
		if readerErr != nil || readerResult != want {
			t.Fatalf("reader input=%x got=%+v err=%v want=%+v", input, readerResult, readerErr, want)
		}
	})
}

func TestEmptySeparatorAndLeafKeyBoundaries(t *testing.T) {
	pages := map[int64][]byte{
		0: mustLeafPage(t, 1),
		1: mustLeafPage(t, storagebplusleafpage.NoNextPage, leafEntry("a")),
		2: mustInternalPage(t, storagebplusinternalpage.Internal{LeftPage: 0, Separators: []storagebplusinternalpage.Separator{{Key: []byte{}, RightPage: 1}}}),
	}
	tree := imageTree{catalogID: 9, catalog: mustRoot(t, 2), pages: pages}
	assertValidation(t, tree, Report{RootID: 2, Height: 2, Pages: 3, Leaves: 2}, nil)
	pages[0] = mustLeafPage(t, 1, leafEntry("a"))
	assertValidation(t, tree, Report{}, ErrTreeRange)
	pages[0] = mustLeafPage(t, 1)
	pages[1] = mustLeafPage(t, storagebplusleafpage.NoNextPage, leafEntry(""))
	assertValidation(t, tree, Report{RootID: 2, Height: 2, Pages: 3, Leaves: 2}, nil)
}
