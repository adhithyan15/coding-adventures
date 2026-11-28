package storagebpluspathadmission

import (
	"bytes"
	"errors"
	"math/rand"
	"reflect"
	"testing"

	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
)

const modelPortablePageIDLimit uint64 = 9_007_199_254_740_991

func makeCatalog(t *testing.T, width int64, root int64) []byte {
	t.Helper()
	image, err := storagebplusrootpage.Encode(width, root)
	if err != nil {
		t.Fatal(err)
	}
	return image
}

func makeSimpleSnapshot(t *testing.T, separators [][]byte, key []byte, leafKeys [][]byte) storagebpluscataloglookup.Snapshot {
	t.Helper()
	node := storagebplusinternalpage.Internal{LeftPage: 2, Separators: make([]storagebplusinternalpage.Separator, len(separators))}
	for i, separator := range separators {
		node.Separators[i] = storagebplusinternalpage.Separator{Key: append([]byte(nil), separator...), RightPage: 2}
	}
	root, err := storagebplusinternalpage.Encode(512, node)
	if err != nil {
		t.Fatal(err)
	}
	entries := make([]storagebplusleafpage.Entry, len(leafKeys))
	for i, leafKey := range leafKeys {
		entries[i] = storagebplusleafpage.Entry{Key: append([]byte(nil), leafKey...), Value: []byte{byte(i + 1)}}
	}
	leaf, err := storagebplusleafpage.Encode(512, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: entries})
	if err != nil {
		t.Fatal(err)
	}
	ordinal := directOrdinal(separators, key)
	return storagebpluscataloglookup.Snapshot{
		CatalogID:    0,
		CatalogImage: makeCatalog(t, 512, 1),
		Path: storagebpluspointtraversal.Path{
			Ancestors: []storagebpluspointtraversal.Ancestor{{PageID: 1, Image: root, ChildOrdinal: ordinal}},
			LeafID:    2,
			Leaf:      leaf,
		},
	}
}

func directOrdinal(separators [][]byte, key []byte) int {
	ordinal := 0
	for _, separator := range separators {
		if bytes.Compare(separator, key) <= 0 {
			ordinal++
		}
	}
	return ordinal
}

func referenceInRange(key, lower []byte, hasLower bool, upper []byte, hasUpper bool) bool {
	if hasLower && bytes.Compare(key, lower) < 0 {
		return false
	}
	if hasUpper && bytes.Compare(key, upper) >= 0 {
		return false
	}
	return true
}

func TestFiniteIndependentRouteAndRangeModel(t *testing.T) {
	separatorSets := [][][]byte{
		nil,
		{[]byte{}},
		{[]byte("a")},
		{[]byte("a"), []byte("ab")},
		{[]byte{}, []byte("a")},
		{[]byte("ab"), []byte("b"), []byte{0xff}},
	}
	queries := [][]byte{nil, {}, {0}, []byte("a"), []byte("aa"), []byte("ab"), []byte("b"), {0xff}, {0xff, 0}}
	for _, separators := range separatorSets {
		for _, query := range queries {
			ordinal := directOrdinal(separators, query)
			snapshot := makeSimpleSnapshot(t, separators, query, [][]byte{query})
			lower, hasLower := []byte(nil), ordinal > 0
			upper, hasUpper := []byte(nil), ordinal < len(separators)
			if hasLower {
				lower = separators[ordinal-1]
			}
			if hasUpper {
				upper = separators[ordinal]
			}
			if !referenceInRange(query, lower, hasLower, upper, hasUpper) || Validate(snapshot, query) != nil {
				t.Fatalf("valid model path rejected separators=%q key=%q ordinal=%d", separators, query, ordinal)
			}
			if len(separators) > 0 {
				wrong := snapshot
				wrong.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), snapshot.Path.Ancestors...)
				if ordinal == 0 {
					wrong.Path.Ancestors[0].ChildOrdinal = ordinal + 1
				} else {
					wrong.Path.Ancestors[0].ChildOrdinal = ordinal - 1
				}
				if Validate(wrong, query) == nil {
					t.Fatalf("wrong ordinal admitted despite independent key-order model: seps=%q key=%q ordinal=%d", separators, query, wrong.Path.Ancestors[0].ChildOrdinal)
				}
			}
		}
	}
}

func TestNilRootLeafAndEmptyBoundaryKeys(t *testing.T) {
	leaf, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	rootLeaf := storagebpluscataloglookup.Snapshot{CatalogID: 0, CatalogImage: makeCatalog(t, 64, 1), Path: storagebpluspointtraversal.Path{LeafID: 1, Leaf: leaf}}
	if err := Validate(rootLeaf, nil); err != nil {
		t.Fatalf("root-leaf empty path: %v", err)
	}
	upperEmpty := makeSimpleSnapshot(t, [][]byte{{}}, nil, nil)
	upperEmpty.Path.Ancestors[0].ChildOrdinal = 0
	if err := Validate(upperEmpty, nil); !errors.Is(err, ErrPathRange) {
		t.Fatalf("empty exclusive upper bound: %v", err)
	}
	lowerEmpty := makeSimpleSnapshot(t, [][]byte{{}}, []byte{}, [][]byte{{}})
	lowerEmpty.Path.Ancestors[0].ChildOrdinal = 1
	if err := Validate(lowerEmpty, []byte{}); err != nil {
		t.Fatalf("empty inclusive lower bound: %v", err)
	}
}

func TestPathAdmissionErrorOrderAndExactLowerErrors(t *testing.T) {
	base := makeSimpleSnapshot(t, [][]byte{[]byte("m")}, []byte("m"), [][]byte{[]byte("m")})
	badCatalog := base
	badCatalog.CatalogImage = []byte{1}
	if err := Validate(badCatalog, []byte("m")); !errors.Is(err, storagebplusrootpage.ErrRootWidth) {
		t.Fatalf("catalog decoder precedence: %v", err)
	}
	vacant := base
	vacant.CatalogImage = make([]byte, 512)
	vacant.Path.Ancestors = make([]storagebpluspointtraversal.Ancestor, storagebpluspointtraversal.MaxTraversalPages)
	if err := Validate(vacant, nil); !errors.Is(err, ErrVacantCatalog) {
		t.Fatalf("vacant catalog precedence: %v", err)
	}
	tooDeep := base
	tooDeep.Path.Ancestors = make([]storagebpluspointtraversal.Ancestor, storagebpluspointtraversal.MaxTraversalPages)
	if err := Validate(tooDeep, nil); !errors.Is(err, ErrPathDepth) {
		t.Fatalf("path depth precedence: %v", err)
	}
	badID := base
	badID.CatalogID = -1
	if err := Validate(badID, []byte("m")); !errors.Is(err, ErrPathPageID) {
		t.Fatalf("catalog page ID: %v", err)
	}
	badID = base
	badID.Path.LeafID = int64(modelPortablePageIDLimit)
	if err := Validate(badID, []byte("m")); !errors.Is(err, ErrPathPageID) {
		t.Fatalf("leaf page ID: %v", err)
	}
	alias := base
	alias.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), base.Path.Ancestors...)
	alias.Path.Ancestors[0].PageID = alias.CatalogID
	if err := Validate(alias, []byte("m")); !errors.Is(err, ErrPathAlias) {
		t.Fatalf("alias before root mismatch: %v", err)
	}
	wrongRoot := base
	wrongRoot.CatalogImage = makeCatalog(t, 512, 7)
	if err := Validate(wrongRoot, []byte("m")); !errors.Is(err, ErrPathRoot) {
		t.Fatalf("root mismatch: %v", err)
	}
	wrongWidth := base
	wrongWidth.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), base.Path.Ancestors...)
	wrongWidth.Path.Ancestors[0].Image = make([]byte, 64)
	if err := Validate(wrongWidth, []byte("m")); !errors.Is(err, ErrPathWidth) {
		t.Fatalf("ancestor width: %v", err)
	}
	wrongWidth = base
	wrongWidth.Path.Leaf = make([]byte, 64)
	if err := Validate(wrongWidth, []byte("m")); !errors.Is(err, ErrPathWidth) {
		t.Fatalf("leaf width: %v", err)
	}
	badInternal := base
	badInternal.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), base.Path.Ancestors...)
	badInternal.Path.Ancestors[0].Image = make([]byte, 512)
	wantInternalErr := func() error {
		_, err := storagebplusinternalpage.Decode(badInternal.Path.Ancestors[0].Image)
		return err
	}()
	if err := Validate(badInternal, []byte("m")); err != wantInternalErr {
		t.Fatalf("internal decoder error changed: got %v want %v", err, wantInternalErr)
	}
	badOrdinal := base
	badOrdinal.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), base.Path.Ancestors...)
	badOrdinal.Path.Ancestors[0].ChildOrdinal = 2
	if err := Validate(badOrdinal, []byte("m")); !errors.Is(err, ErrPathOrdinal) {
		t.Fatalf("ordinal before link/range: %v", err)
	}
	badOrdinal.Path.Ancestors[0].ChildOrdinal = -1
	if err := Validate(badOrdinal, []byte("m")); !errors.Is(err, ErrPathOrdinal) {
		t.Fatalf("negative ordinal: %v", err)
	}
	badLink := base
	badLink.Path.LeafID = 8
	if err := Validate(badLink, []byte("a")); !errors.Is(err, ErrPathLink) {
		t.Fatalf("link before range: %v", err)
	}
	outOfRange := base
	badLeaf, err := storagebplusleafpage.Encode(512, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("l"), Value: []byte("v")}}})
	if err != nil {
		t.Fatal(err)
	}
	outOfRange.Path.Leaf = badLeaf
	if err := Validate(outOfRange, []byte("m")); !errors.Is(err, ErrPathRange) {
		t.Fatalf("leaf range: %v", err)
	}
	badLeafImage := base
	badLeafImage.Path.Leaf = make([]byte, 512)
	wantLeafErr := func() error { _, err := storagebplusleafpage.Decode(badLeafImage.Path.Leaf); return err }()
	if err := Validate(badLeafImage, []byte("m")); err != wantLeafErr {
		t.Fatalf("leaf decoder error changed: got %v want %v", err, wantLeafErr)
	}
}

func TestPageIDsAreCheckedInCatalogAndVisitOrder(t *testing.T) {
	base := makeSimpleSnapshot(t, [][]byte{[]byte("m")}, []byte("m"), [][]byte{[]byte("m")})
	base.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), base.Path.Ancestors...)
	base.Path.Ancestors = append(base.Path.Ancestors, storagebpluspointtraversal.Ancestor{PageID: int64(modelPortablePageIDLimit)})
	if err := Validate(base, []byte("m")); !errors.Is(err, ErrPathPageID) {
		t.Fatalf("visit-order invalid ID: %v", err)
	}
	base.Path.Ancestors[1].PageID = 2
	base.Path.LeafID = 2
	if err := Validate(base, []byte("m")); !errors.Is(err, ErrPathAlias) {
		t.Fatalf("tree alias: %v", err)
	}
}

func TestNestedRangesIntersectAndCoverEveryLeafKey(t *testing.T) {
	const width int64 = 512
	root, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}}})
	if err != nil {
		t.Fatal(err)
	}
	child, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{LeftPage: 3, Separators: []storagebplusinternalpage.Separator{{Key: []byte("t"), RightPage: 3}}})
	if err != nil {
		t.Fatal(err)
	}
	leaf, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("m"), Value: []byte("lo")}, {Key: []byte("n"), Value: []byte("hit")}, {Key: []byte("s"), Value: []byte("hi")}}})
	if err != nil {
		t.Fatal(err)
	}
	snapshot := storagebpluscataloglookup.Snapshot{CatalogID: 0, CatalogImage: makeCatalog(t, width, 1), Path: storagebpluspointtraversal.Path{
		Ancestors: []storagebpluspointtraversal.Ancestor{{PageID: 1, Image: root, ChildOrdinal: 1}, {PageID: 2, Image: child, ChildOrdinal: 0}},
		LeafID:    3,
		Leaf:      leaf,
	}}
	if err := Validate(snapshot, []byte("n")); err != nil {
		t.Fatalf("nested intersection should admit n: %v", err)
	}
	if err := Validate(snapshot, []byte("t")); !errors.Is(err, ErrPathRange) {
		t.Fatalf("exclusive nested upper endpoint: %v", err)
	}
}

func TestPathAdmissionChecksEveryLeafKey(t *testing.T) {
	snapshot := makeSimpleSnapshot(t, [][]byte{[]byte("m")}, []byte("m"), [][]byte{[]byte("l"), []byte("m")})
	if err := Validate(snapshot, []byte("m")); !errors.Is(err, ErrPathRange) {
		t.Fatalf("leaf entry outside selected range accepted: %v", err)
	}
}

func TestMaxTraversalDepthIsAdmitted(t *testing.T) {
	const width int64 = 64
	const catalogID int64 = 1000
	ancestors := make([]storagebpluspointtraversal.Ancestor, storagebpluspointtraversal.MaxTraversalPages-1)
	for i := range ancestors {
		pageID := int64(i)
		child, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{LeftPage: pageID + 1})
		if err != nil {
			t.Fatal(err)
		}
		ancestors[i] = storagebpluspointtraversal.Ancestor{PageID: pageID, Image: child, ChildOrdinal: 0}
	}
	leaf, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	snapshot := storagebpluscataloglookup.Snapshot{CatalogID: catalogID, CatalogImage: makeCatalog(t, width, 0), Path: storagebpluspointtraversal.Path{Ancestors: ancestors, LeafID: storagebpluspointtraversal.MaxTraversalPages - 1, Leaf: leaf}}
	if err := Validate(snapshot, nil); err != nil {
		t.Fatalf("maximum admitted path: %v", err)
	}
}

func TestInputsRemainUnchanged(t *testing.T) {
	snapshot := makeSimpleSnapshot(t, [][]byte{[]byte("m")}, []byte("m"), [][]byte{[]byte("m")})
	before := cloneSnapshot(snapshot)
	key := []byte("m")
	keyBefore := append([]byte(nil), key...)
	if err := Validate(snapshot, key); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(snapshot, before) || !bytes.Equal(key, keyBefore) {
		t.Fatal("Validate modified supplied snapshot or key")
	}
}

func cloneSnapshot(snapshot storagebpluscataloglookup.Snapshot) storagebpluscataloglookup.Snapshot {
	copy := snapshot
	copy.CatalogImage = append([]byte(nil), snapshot.CatalogImage...)
	copy.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), snapshot.Path.Ancestors...)
	for i := range copy.Path.Ancestors {
		copy.Path.Ancestors[i].Image = append([]byte(nil), snapshot.Path.Ancestors[i].Image...)
	}
	copy.Path.Leaf = append([]byte(nil), snapshot.Path.Leaf...)
	return copy
}

func TestSeededIndependentRouteAndRangeOracle(t *testing.T) {
	rng := rand.New(rand.NewSource(1371))
	for run := 0; run < 2500; run++ {
		values := make([]int, 1+rng.Intn(6))
		for i := range values {
			values[i] = rng.Intn(240)
		}
		for i := 1; i < len(values); i++ {
			for j := i; j > 0 && values[j] < values[j-1]; j-- {
				values[j], values[j-1] = values[j-1], values[j]
			}
		}
		separators := make([][]byte, 0, len(values))
		for _, value := range values {
			key := []byte{byte(value)}
			if len(separators) == 0 || !bytes.Equal(separators[len(separators)-1], key) {
				separators = append(separators, key)
			}
		}
		query := []byte{byte(rng.Intn(256))}
		ordinal := directOrdinal(separators, query)
		snapshot := makeSimpleSnapshot(t, separators, query, [][]byte{query})
		if !referenceInRange(query, boundAt(separators, ordinal-1, ordinal > 0), ordinal > 0, boundAt(separators, ordinal, ordinal < len(separators)), ordinal < len(separators)) || Validate(snapshot, query) != nil {
			t.Fatalf("seeded valid path %d rejected", run)
		}
		if len(separators) > 0 {
			mutated := cloneSnapshot(snapshot)
			mutated.Path.Ancestors[0].ChildOrdinal = (ordinal + 1) % (len(separators) + 1)
			wantValid := mutated.Path.Ancestors[0].ChildOrdinal == ordinal
			if wantValid != (Validate(mutated, query) == nil) {
				t.Fatalf("seeded model mismatch %d", run)
			}
		}
	}
}

func boundAt(values [][]byte, index int, present bool) []byte {
	if !present {
		return nil
	}
	return values[index]
}

func FuzzPathAdmissionMatchesOrdinalModel(f *testing.F) {
	f.Add([]byte("mab"), []byte("m"))
	f.Add([]byte{}, []byte{})
	f.Add([]byte{0, 1, 2, 255}, []byte{1, 2})
	f.Fuzz(func(t *testing.T, input, query []byte) {
		if len(input) > 16 || len(query) > 64 {
			t.Skip()
		}
		ordered := make([]byte, 0, len(input))
		seen := [256]bool{}
		for _, value := range input {
			if !seen[value] {
				ordered = append(ordered, value)
				seen[value] = true
			}
		}
		for i := 1; i < len(ordered); i++ {
			for j := i; j > 0 && ordered[j] < ordered[j-1]; j-- {
				ordered[j], ordered[j-1] = ordered[j-1], ordered[j]
			}
		}
		separators := make([][]byte, len(ordered))
		for i, value := range ordered {
			if value == 0 {
				separators[i] = []byte{}
			} else {
				separators[i] = []byte{value}
			}
		}
		ordinal := directOrdinal(separators, query)
		snapshot := makeSimpleSnapshot(t, separators, query, [][]byte{query})
		if err := Validate(snapshot, query); err != nil {
			t.Fatalf("model-valid route rejected: %v", err)
		}
		if len(separators) != 0 {
			wrong := cloneSnapshot(snapshot)
			wrong.Path.Ancestors[0].ChildOrdinal = (ordinal + 1) % (len(separators) + 1)
			if err := Validate(wrong, query); !errors.Is(err, ErrPathRange) {
				t.Fatalf("wrong ordinal refusal=%v", err)
			}
		}
	})
}

var _ = modelPortablePageIDLimit
