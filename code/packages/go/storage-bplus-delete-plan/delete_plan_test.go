package storagebplusdeleteplan

import (
	"bytes"
	"fmt"
	"math/rand"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafchainscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-chain-scan"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebpluspathadmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-path-admission"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

const pageWidth int64 = 64

type treeImage struct {
	catalog []byte
	pages   map[int64][]byte
	root    int64
	first   int64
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

func mustCatalog(t *testing.T, rootID int64) []byte {
	t.Helper()
	image, err := storagebplusrootpage.Encode(pageWidth, rootID)
	if err != nil {
		t.Fatal(err)
	}
	return image
}

func snapshotFor(catalog []byte, catalogID int64, ancestors []storagebpluspointtraversal.Ancestor, leafID int64, leaf []byte) storagebpluscataloglookup.Snapshot {
	return storagebpluscataloglookup.Snapshot{
		CatalogID:    catalogID,
		CatalogImage: catalog,
		Path: storagebpluspointtraversal.Path{
			Ancestors: ancestors,
			LeafID:    leafID,
			Leaf:      leaf,
		},
	}
}

func twoLeafTree(t *testing.T, rightEntries ...storagebplusleafpage.Entry) (treeImage, storagebpluscataloglookup.Snapshot) {
	t.Helper()
	catalog := mustCatalog(t, 1)
	root := mustInternal(t, 2, storagebplusinternalpage.Separator{Key: []byte("m"), RightPage: 3})
	left := mustLeaf(t, 3, storagebplusleafpage.Entry{Key: []byte("a"), Value: []byte("A")})
	right := mustLeaf(t, storagebplusleafpage.NoNextPage, rightEntries...)
	pages := map[int64][]byte{1: root, 2: left, 3: right}
	snapshot := snapshotFor(catalog, 0, []storagebpluspointtraversal.Ancestor{{PageID: 1, Image: root, ChildOrdinal: 1}}, 3, right)
	return treeImage{catalog: catalog, pages: pages, root: 1, first: 2}, snapshot
}

func deepTreeAndSnapshot(t *testing.T) (treeImage, storagebpluscataloglookup.Snapshot) {
	t.Helper()
	catalog := mustCatalog(t, 1)
	root := mustInternal(t, 2, storagebplusinternalpage.Separator{Key: []byte("m"), RightPage: 3})
	left := mustInternal(t, 4, storagebplusinternalpage.Separator{Key: []byte("g"), RightPage: 5})
	right := mustInternal(t, 6, storagebplusinternalpage.Separator{Key: []byte("t"), RightPage: 7})
	pages := map[int64][]byte{
		1: root,
		2: left,
		3: right,
		4: mustLeaf(t, 5, storagebplusleafpage.Entry{Key: []byte("a"), Value: []byte("A")}),
		5: mustLeaf(t, 6, storagebplusleafpage.Entry{Key: []byte("g"), Value: []byte("G")}, storagebplusleafpage.Entry{Key: []byte("h"), Value: []byte("H")}),
		6: mustLeaf(t, 7, storagebplusleafpage.Entry{Key: []byte("n"), Value: []byte("N")}),
		7: mustLeaf(t, storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: []byte("t"), Value: []byte("T")}, storagebplusleafpage.Entry{Key: []byte("z"), Value: []byte("Z")}),
	}
	snapshot := snapshotFor(catalog, 0, []storagebpluspointtraversal.Ancestor{
		{PageID: 1, Image: root, ChildOrdinal: 0},
		{PageID: 2, Image: left, ChildOrdinal: 1},
	}, 5, pages[5])
	return treeImage{catalog: catalog, pages: pages, root: 1, first: 4}, snapshot
}

func rootLeafSnapshot(t *testing.T) storagebpluscataloglookup.Snapshot {
	t.Helper()
	leaf := mustLeaf(t, storagebplusleafpage.NoNextPage, storagebplusleafpage.Entry{Key: []byte("x"), Value: []byte("X")})
	return snapshotFor(mustCatalog(t, 1), 0, nil, 1, leaf)
}

func cloneTree(tree treeImage) treeImage {
	clone := treeImage{catalog: append([]byte(nil), tree.catalog...), pages: make(map[int64][]byte, len(tree.pages)), root: tree.root, first: tree.first}
	for id, page := range tree.pages {
		clone.pages[id] = append([]byte(nil), page...)
	}
	return clone
}

func cloneSnapshot(snapshot storagebpluscataloglookup.Snapshot) storagebpluscataloglookup.Snapshot {
	copyOf := snapshot
	copyOf.CatalogImage = append([]byte(nil), snapshot.CatalogImage...)
	copyOf.Path.Leaf = append([]byte(nil), snapshot.Path.Leaf...)
	copyOf.Path.Ancestors = append([]storagebpluspointtraversal.Ancestor(nil), snapshot.Path.Ancestors...)
	for i := range copyOf.Path.Ancestors {
		copyOf.Path.Ancestors[i].Image = append([]byte(nil), snapshot.Path.Ancestors[i].Image...)
	}
	return copyOf
}

func isZeroPlan(plan Result) bool { return !plan.Removed && plan.Images == nil }

func applyPlan(t *testing.T, tree treeImage, plan Result) treeImage {
	t.Helper()
	updated := cloneTree(tree)
	if !plan.Removed {
		if plan.Images != nil {
			t.Fatalf("miss plan contains images: %+v", plan)
		}
		return updated
	}
	if len(plan.Images) != 1 {
		t.Fatalf("successful plan has %d images", len(plan.Images))
	}
	image := plan.Images[0]
	updated.pages[image.PageID] = append([]byte(nil), image.Image...)
	return updated
}

func sortedModel(tree treeImage) []storagebplusleafpage.Entry {
	leaves := make([]storagebplusleafpage.Entry, 0)
	leafID := tree.first
	for leafID != storagebplusleafpage.NoNextPage {
		leaf, err := storagebplusleafpage.Decode(tree.pages[leafID])
		if err != nil {
			panic(err)
		}
		leaves = append(leaves, leaf.Entries...)
		leafID = leaf.NextPage
	}
	return leaves
}

func modelFind(entries []storagebplusleafpage.Entry, key []byte) ([]byte, bool) {
	for _, entry := range entries {
		if bytes.Equal(entry.Key, key) {
			return entry.Value, true
		}
	}
	return nil, false
}

func equalEntryVectors(a, b []storagebplusleafpage.Entry) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if !bytes.Equal(a[i].Key, b[i].Key) || !bytes.Equal(a[i].Value, b[i].Value) {
			return false
		}
	}
	return true
}

func memoryDeviceFor(t *testing.T, tree treeImage) (*memoryblockdevice.Memory, storagepagelayout.Layout) {
	t.Helper()
	pageCount := int64(1)
	for id := range tree.pages {
		if id+1 > pageCount {
			pageCount = id + 1
		}
	}
	geometry := blockdevicecontract.Geometry{BlockCount: pageCount * 8, BytesPerBlock: 8}
	layout := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: pageCount, BlocksPerPage: 8}
	device, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := pager.WritePage(0, tree.catalog); err != nil {
		t.Fatal(err)
	}
	for id, page := range tree.pages {
		if _, err := pager.WritePage(id, page); err != nil {
			t.Fatal(err)
		}
	}
	if err := pager.Flush(); err != nil {
		t.Fatal(err)
	}
	return device, layout
}

func assertMaterializedModel(t *testing.T, tree treeImage, entries []storagebplusleafpage.Entry) {
	t.Helper()
	if _, err := storagebplusimagevalidation.Validate(0, tree.catalog, tree.pages); err != nil {
		t.Fatalf("whole image invalid after apply: %v", err)
	}
	gotScan := sortedModel(tree)
	if !equalEntryVectors(gotScan, entries) {
		t.Fatalf("leaf chain=%v want model=%v", gotScan, entries)
	}
	device, layout := memoryDeviceFor(t, tree)
	for _, key := range [][]byte{[]byte("a"), []byte("g"), []byte("h"), []byte("m"), []byte("n"), []byte("t"), []byte("z"), []byte("missing")} {
		got, present, err := storagebpluspointtraversal.Lookup(device, layout, tree.root, key)
		want, wantPresent := modelFind(entries, key)
		if err != nil || present != wantPresent || !bytes.Equal(got, want) {
			t.Fatalf("point lookup %q=(%q,%v,%v) want (%q,%v,nil)", key, got, present, err, want, wantPresent)
		}
	}
	scan, err := storagebplusleafchainscan.Scan(device, layout, tree.first, 32)
	if err != nil || !equalEntryVectors(scan, entries) {
		t.Fatalf("device scan=%v err=%v model=%v", scan, err, entries)
	}
}

func TestDeletePlanRootLeafAndEmptyRoot(t *testing.T) {
	snapshot := rootLeafSnapshot(t)
	before := cloneSnapshot(snapshot)
	plan, err := Delete(snapshot, []byte("x"))
	if err != nil || !plan.Removed || len(plan.Images) != 1 || plan.Images[0].PageID != snapshot.Path.LeafID {
		t.Fatalf("root-leaf plan=(%+v,%v)", plan, err)
	}
	leaf, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	if err != nil || len(leaf.Entries) != 0 || leaf.NextPage != storagebplusleafpage.NoNextPage {
		t.Fatalf("empty root leaf=(%+v,%v)", leaf, err)
	}
	if !bytes.Equal(snapshot.CatalogImage, before.CatalogImage) || !bytes.Equal(snapshot.Path.Leaf, before.Path.Leaf) {
		t.Fatal("planning changed the captured snapshot")
	}
}

func TestDeletePlanRightLowerBoundMayEmptyNonrootLeaf(t *testing.T) {
	tree, snapshot := twoLeafTree(t, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")})
	parentBefore := append([]byte(nil), snapshot.Path.Ancestors[0].Image...)
	plan, err := Delete(snapshot, []byte("m"))
	if err != nil || !plan.Removed || len(plan.Images) != 1 || plan.Images[0].PageID != 3 {
		t.Fatalf("equality-at-lower-bound plan=(%+v,%v)", plan, err)
	}
	leaf, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	if err != nil || len(leaf.Entries) != 0 || leaf.NextPage != storagebplusleafpage.NoNextPage {
		t.Fatalf("nonroot empty leaf=(%+v,%v)", leaf, err)
	}
	if !bytes.Equal(parentBefore, snapshot.Path.Ancestors[0].Image) || !bytes.Equal(parentBefore, tree.pages[1]) {
		t.Fatal("plan edited its parent separator")
	}
	updated := applyPlan(t, tree, plan)
	assertMaterializedModel(t, updated, []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("A")}})
}

func TestDeletePlanDeepEqualityRouteAndIndependentMapPointScanModel(t *testing.T) {
	tree, snapshot := deepTreeAndSnapshot(t)
	plan, err := Delete(snapshot, []byte("g"))
	if err != nil || !plan.Removed || len(plan.Images) != 1 || plan.Images[0].PageID != 5 {
		t.Fatalf("deep lower-bound plan=(%+v,%v)", plan, err)
	}
	if !bytes.Equal(snapshot.Path.Leaf, tree.pages[5]) {
		t.Fatal("planning changed source leaf")
	}
	updated := applyPlan(t, tree, plan)
	model := []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: []byte("A")},
		{Key: []byte("h"), Value: []byte("H")},
		{Key: []byte("n"), Value: []byte("N")},
		{Key: []byte("t"), Value: []byte("T")},
		{Key: []byte("z"), Value: []byte("Z")},
	}
	assertMaterializedModel(t, updated, model)
}

func TestDeletePlanMissReturnsZeroAndKeepsEverySnapshotByte(t *testing.T) {
	_, snapshot := deepTreeAndSnapshot(t)
	before := cloneSnapshot(snapshot)
	plan, err := Delete(snapshot, []byte("i"))
	if err != nil || !isZeroPlan(plan) {
		t.Fatalf("missing key result=(%+v,%v)", plan, err)
	}
	if !bytes.Equal(snapshot.CatalogImage, before.CatalogImage) || !bytes.Equal(snapshot.Path.Leaf, before.Path.Leaf) || !reflect.DeepEqual(snapshot.Path.Ancestors, before.Path.Ancestors) {
		t.Fatal("miss changed captured path")
	}
}

func TestDeletePlanForwardsPathAndLeafCodecErrorsExactly(t *testing.T) {
	t.Run("path link", func(t *testing.T) {
		_, snapshot := twoLeafTree(t, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")})
		snapshot.Path.Ancestors[0].ChildOrdinal = 0
		plan, err := Delete(snapshot, []byte("m"))
		if !isZeroPlan(plan) || err != storagebpluspathadmission.ErrPathLink {
			t.Fatalf("path refusal=(%+v,%v)", plan, err)
		}
	})
	t.Run("leaf codec", func(t *testing.T) {
		_, snapshot := twoLeafTree(t, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")})
		snapshot.Path.Leaf[0] = 'X'
		plan, err := Delete(snapshot, []byte("m"))
		if !isZeroPlan(plan) || err == nil {
			t.Fatalf("malformed-leaf miss=(%+v,%v)", plan, err)
		}
		if err.Error() != "slotted page magic is invalid" {
			t.Fatalf("leaf codec error identity=%v", err)
		}
	})
}

func TestDeletePlanVacantCatalogAndDetachedImage(t *testing.T) {
	blank := make([]byte, pageWidth)
	snapshot := snapshotFor(blank, 0, nil, 0, nil)
	if plan, err := Delete(snapshot, []byte("x")); !isZeroPlan(plan) || err != storagebpluspathadmission.ErrVacantCatalog {
		t.Fatalf("vacant plan=(%+v,%v)", plan, err)
	}
	_, snapshot = twoLeafTree(t, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")})
	original := append([]byte(nil), snapshot.Path.Leaf...)
	keyAt := bytes.Index(snapshot.Path.Leaf, []byte("m"))
	if keyAt < 0 {
		t.Fatal("target key missing from snapshot bytes")
	}
	key := snapshot.Path.Leaf[keyAt : keyAt+1]
	plan, err := Delete(snapshot, key)
	if err != nil || !plan.Removed || len(plan.Images) != 1 {
		t.Fatalf("aliased-key plan=(%+v,%v)", plan, err)
	}
	if !bytes.Equal(snapshot.Path.Leaf, original) || key[0] != 'm' {
		t.Fatal("plan mutated snapshot or aliased query bytes")
	}
	plan.Images[0].Image[0] ^= 0xff
	if !bytes.Equal(snapshot.Path.Leaf, original) {
		t.Fatal("planned image aliases captured leaf")
	}
}

func TestWrongPageMutantWitness(t *testing.T) {
	_, snapshot := twoLeafTree(t, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")})
	plan, err := Delete(snapshot, []byte("m"))
	if err != nil || !plan.Removed || len(plan.Images) != 1 || plan.Images[0].PageID != 3 {
		t.Fatalf("selected leaf image witness: plan=%+v err=%v", plan, err)
	}
}

func TestPathAdmissionMutantWitness(t *testing.T) {
	_, snapshot := twoLeafTree(t, storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")})
	snapshot.Path.Ancestors[0].ChildOrdinal = 0
	plan, err := Delete(snapshot, []byte("m"))
	if !isZeroPlan(plan) || err != storagebpluspathadmission.ErrPathLink {
		t.Fatalf("path admission witness: plan=%+v err=%v", plan, err)
	}
}

func TestSeededIndependentDeletePlanModel(t *testing.T) {
	rng := rand.New(rand.NewSource(0xDB13E2))
	for trial := 0; trial < 512; trial++ {
		entries := []storagebplusleafpage.Entry{{Key: []byte("m"), Value: []byte("M")}}
		tree, snapshot := twoLeafTree(t, entries...)
		key := []byte("m")
		if rng.Intn(2) == 0 {
			key = []byte(fmt.Sprintf("x%02d", rng.Intn(10)))
		}
		before := sortedModel(tree)
		plan, err := Delete(snapshot, key)
		if err != nil {
			t.Fatalf("trial=%d key=%q error=%v", trial, key, err)
		}
		updated := applyPlan(t, tree, plan)
		model := append([]storagebplusleafpage.Entry(nil), before...)
		for i, entry := range model {
			if bytes.Equal(entry.Key, key) {
				model = append(model[:i], model[i+1:]...)
				break
			}
		}
		assertMaterializedModel(t, updated, model)
	}
}

func FuzzDeletePlanAgainstMap(f *testing.F) {
	for _, seed := range [][]byte{{}, {'m'}, {'q'}, {0x80, 0xff}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, key []byte) {
		if len(key) > 128 {
			t.Skip()
		}
		tree, rightSnapshot := twoLeafTree(t,
			storagebplusleafpage.Entry{Key: []byte("m"), Value: []byte("M")},
			storagebplusleafpage.Entry{Key: []byte("z"), Value: []byte("Z")},
		)
		root := tree.pages[1]
		leftSnapshot := snapshotFor(tree.catalog, 0, []storagebpluspointtraversal.Ancestor{{PageID: 1, Image: root, ChildOrdinal: 0}}, 2, tree.pages[2])
		snapshot := rightSnapshot
		if bytes.Compare(key, []byte("m")) < 0 {
			snapshot = leftSnapshot
		}
		plan, err := Delete(snapshot, key)
		if err != nil {
			t.Fatal(err)
		}
		updated := applyPlan(t, tree, plan)
		model := sortedModel(tree)
		for i, entry := range model {
			if bytes.Equal(entry.Key, key) {
				model = append(model[:i], model[i+1:]...)
				break
			}
		}
		assertMaterializedModel(t, updated, model)
	})
}
