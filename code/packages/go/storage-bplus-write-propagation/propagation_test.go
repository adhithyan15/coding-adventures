package storagebpluswritepropagation

import (
	"bytes"
	"errors"
	"reflect"
	"sort"
	"testing"

	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusinternalinsert "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-insert"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafsplit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-split"
	storagebpluspathadmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-path-admission"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const modelPortableID = uint64(9_007_199_254_740_991)

func pageLeaf(t *testing.T, width int64, entries []storagebplusleafpage.Entry, next int64) []byte {
	t.Helper()
	image, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{Entries: entries, NextPage: next})
	if err != nil {
		t.Fatal(err)
	}
	return image
}

func pageInternal(t *testing.T, width int64, left int64, separators []storagebplusinternalpage.Separator) []byte {
	t.Helper()
	image, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{LeftPage: left, Separators: separators})
	if err != nil {
		t.Fatal(err)
	}
	return image
}

func rootCatalog(t *testing.T, width, root int64) []byte {
	t.Helper()
	image, err := storagebplusrootpage.Encode(width, root)
	if err != nil {
		t.Fatal(err)
	}
	return image
}

func rootLeafSnapshot(t *testing.T, width int64, entries []storagebplusleafpage.Entry, next int64) storagebpluscataloglookup.Snapshot {
	t.Helper()
	return storagebpluscataloglookup.Snapshot{
		CatalogID: 0, CatalogImage: rootCatalog(t, width, 1),
		Path: storagebpluspointtraversal.Path{LeafID: 1, Leaf: pageLeaf(t, width, entries, next)},
	}
}

func oneLevelSnapshot(t *testing.T, width int64, separators []storagebplusinternalpage.Separator, leafEntries []storagebplusleafpage.Entry, leafID int64, ordinal int) storagebpluscataloglookup.Snapshot {
	t.Helper()
	left := int64(9)
	if ordinal == len(separators) {
		if len(separators) == 0 {
			left = leafID
		} else {
			left = separators[len(separators)-1].RightPage
		}
	}
	if len(separators) == 0 {
		left = leafID
	}
	root := pageInternal(t, width, left, separators)
	return storagebpluscataloglookup.Snapshot{
		CatalogID: 0, CatalogImage: rootCatalog(t, width, 1),
		Path: storagebpluspointtraversal.Path{
			Ancestors: []storagebpluspointtraversal.Ancestor{{PageID: 1, Image: root, ChildOrdinal: ordinal}},
			LeafID:    leafID, Leaf: pageLeaf(t, width, leafEntries, storagebplusleafpage.NoNextPage),
		},
	}
}

func cloneSnapshot(snapshot storagebpluscataloglookup.Snapshot) storagebpluscataloglookup.Snapshot {
	clone := snapshot
	clone.CatalogImage = append([]byte(nil), snapshot.CatalogImage...)
	clone.Path.Leaf = append([]byte(nil), snapshot.Path.Leaf...)
	if snapshot.Path.Ancestors != nil {
		clone.Path.Ancestors = make([]storagebpluspointtraversal.Ancestor, len(snapshot.Path.Ancestors))
		for i, ancestor := range snapshot.Path.Ancestors {
			clone.Path.Ancestors[i] = ancestor
			clone.Path.Ancestors[i].Image = append([]byte(nil), ancestor.Image...)
		}
	}
	return clone
}

func isZeroPlan(plan Plan) bool {
	return plan.RootID == 0 && plan.Allocations == 0 && plan.Images == nil
}

func imageIDs(plan Plan) []int64 {
	ids := make([]int64, len(plan.Images))
	for i, image := range plan.Images {
		ids[i] = image.PageID
	}
	return ids
}

func TestFittingLeafEditUsesOneImageAndIgnoresUnusedAllocations(t *testing.T) {
	snapshot := rootLeafSnapshot(t, 512, []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("old")}}, storagebplusleafpage.NoNextPage)
	before := cloneSnapshot(snapshot)
	plan, err := Upsert(snapshot, []byte("a"), []byte("new"), []int64{-1})
	if err != nil {
		t.Fatal(err)
	}
	if plan.RootID != 1 || plan.Allocations != 0 || !reflect.DeepEqual(imageIDs(plan), []int64{1}) {
		t.Fatalf("unexpected plan: %+v", plan)
	}
	got, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Entries) != 1 || !bytes.Equal(got.Entries[0].Value, []byte("new")) {
		t.Fatalf("wrong replacement: %+v", got)
	}
	if !reflect.DeepEqual(snapshot, before) {
		t.Fatal("input snapshot changed")
	}
}

func overflowEntries() []storagebplusleafpage.Entry {
	return []storagebplusleafpage.Entry{{Key: []byte("x"), Value: bytes.Repeat([]byte{1}, 14)}, {Key: []byte("y"), Value: bytes.Repeat([]byte{2}, 14)}}
}

func TestLeafRootSplitReplacesCatalogLast(t *testing.T) {
	snapshot := rootLeafSnapshot(t, 128, overflowEntries(), storagebplusleafpage.NoNextPage)
	plan, err := Upsert(snapshot, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 11})
	if err != nil {
		t.Fatal(err)
	}
	if plan.RootID != 11 || plan.Allocations != 2 || !reflect.DeepEqual(imageIDs(plan), []int64{1, 10, 11, 0}) {
		t.Fatalf("split plan order: %+v", plan)
	}
	left, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Decode(plan.Images[1].Image)
	if err != nil {
		t.Fatal(err)
	}
	if left.NextPage != 10 || right.NextPage != storagebplusleafpage.NoNextPage {
		t.Fatalf("split leaf links: left=%d right=%d", left.NextPage, right.NextPage)
	}
	newRoot, err := storagebplusinternalpage.Decode(plan.Images[2].Image)
	if err != nil {
		t.Fatal(err)
	}
	catalog, err := storagebplusrootpage.Decode(plan.Images[3].Image)
	if err != nil {
		t.Fatal(err)
	}
	if newRoot.LeftPage != 1 || len(newRoot.Separators) != 1 || newRoot.Separators[0].RightPage != 10 || !bytes.Equal(newRoot.Separators[0].Key, right.Entries[0].Key) || !catalog.Present || catalog.PageID != 11 {
		t.Fatalf("root switch mismatch: %+v %+v", newRoot, catalog)
	}
	if len(plan.Images[0].Image) != 128 || len(plan.Images[1].Image) != 128 {
		t.Fatal("split widths changed")
	}
}

func TestLeafSplitStopsAtFirstParentWithRoom(t *testing.T) {
	separators := []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}}
	large := []storagebplusleafpage.Entry{{Key: []byte("x"), Value: bytes.Repeat([]byte{1}, 220)}, {Key: []byte("y"), Value: bytes.Repeat([]byte{2}, 220)}}
	snapshot := oneLevelSnapshot(t, 512, separators, large, 2, 1)
	plan, err := Upsert(snapshot, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{20})
	if err != nil {
		t.Fatal(err)
	}
	if plan.RootID != 1 || plan.Allocations != 1 || !reflect.DeepEqual(imageIDs(plan), []int64{2, 20, 1}) {
		t.Fatalf("parent absorption plan: %+v", plan)
	}
	parent, err := storagebplusinternalpage.Decode(plan.Images[2].Image)
	if err != nil {
		t.Fatal(err)
	}
	if len(parent.Separators) != 2 || !bytes.Equal(parent.Separators[0].Key, []byte("m")) || !bytes.Equal(parent.Separators[1].Key, []byte("y")) || parent.Separators[1].RightPage != 20 {
		t.Fatalf("parent did not absorb split: %+v", parent)
	}
}

func fullInternal(t *testing.T, level byte, left int64, rightmost int64) []byte {
	t.Helper()
	separators := make([]storagebplusinternalpage.Separator, 4)
	for i := range separators {
		separators[i] = storagebplusinternalpage.Separator{Key: []byte{level, byte(i)}, RightPage: int64(30 + i)}
	}
	separators[3].RightPage = rightmost
	return pageInternal(t, 128, left, separators)
}

func TestSplitCascadesThroughParentsAndCreatesCatalogRoot(t *testing.T) {
	rootImage := fullInternal(t, 1, 7, 2)
	childImage := fullInternal(t, 2, 8, 3)
	snapshot := storagebpluscataloglookup.Snapshot{
		CatalogID: 0, CatalogImage: rootCatalog(t, 128, 1),
		Path: storagebpluspointtraversal.Path{
			Ancestors: []storagebpluspointtraversal.Ancestor{
				{PageID: 1, Image: rootImage, ChildOrdinal: 4},
				{PageID: 2, Image: childImage, ChildOrdinal: 4},
			},
			LeafID: 3, Leaf: pageLeaf(t, 128, []storagebplusleafpage.Entry{{Key: []byte{250, 0}, Value: bytes.Repeat([]byte{1}, 14)}, {Key: []byte{250, 1}, Value: bytes.Repeat([]byte{2}, 14)}}, storagebplusleafpage.NoNextPage),
		},
	}
	plan, err := Upsert(snapshot, []byte{250, 2}, bytes.Repeat([]byte{3}, 30), []int64{10, 11, 12, 13})
	if err != nil {
		t.Fatal(err)
	}
	wantIDs := []int64{3, 10, 2, 11, 1, 12, 13, 0}
	if plan.RootID != 13 || plan.Allocations != 4 || !reflect.DeepEqual(imageIDs(plan), wantIDs) {
		t.Fatalf("cascading images=%v root=%d allocations=%d", imageIDs(plan), plan.RootID, plan.Allocations)
	}
	leftLeaf, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	if err != nil {
		t.Fatal(err)
	}
	rightLeaf, err := storagebplusleafpage.Decode(plan.Images[1].Image)
	if err != nil {
		t.Fatal(err)
	}
	if leftLeaf.NextPage != 10 || rightLeaf.NextPage != storagebplusleafpage.NoNextPage || !bytes.Equal(leftLeaf.Entries[0].Key, []byte{250, 0}) || !bytes.Equal(leftLeaf.Entries[1].Key, []byte{250, 1}) || !bytes.Equal(rightLeaf.Entries[0].Key, []byte{250, 2}) {
		t.Fatalf("leaf split contents/links: left=%+v right=%+v", leftLeaf, rightLeaf)
	}
	childLeft, err := storagebplusinternalpage.Decode(plan.Images[2].Image)
	if err != nil {
		t.Fatal(err)
	}
	childRight, err := storagebplusinternalpage.Decode(plan.Images[3].Image)
	if err != nil {
		t.Fatal(err)
	}
	if childLeft.LeftPage != 8 || len(childLeft.Separators) != 2 || !bytes.Equal(childLeft.Separators[1].Key, []byte{2, 1}) || childRight.LeftPage != 32 || len(childRight.Separators) != 2 || childRight.Separators[1].RightPage != 10 || !bytes.Equal(childRight.Separators[1].Key, []byte{250, 2}) {
		t.Fatalf("child internal split: left=%+v right=%+v", childLeft, childRight)
	}
	rootLeft, err := storagebplusinternalpage.Decode(plan.Images[4].Image)
	if err != nil {
		t.Fatal(err)
	}
	rootRight, err := storagebplusinternalpage.Decode(plan.Images[5].Image)
	if err != nil {
		t.Fatal(err)
	}
	if rootLeft.LeftPage != 7 || len(rootLeft.Separators) != 2 || rootRight.LeftPage != 32 || len(rootRight.Separators) != 2 || rootRight.Separators[1].RightPage != 11 {
		t.Fatalf("root internal split: left=%+v right=%+v", rootLeft, rootRight)
	}
	newRoot, err := storagebplusinternalpage.Decode(plan.Images[6].Image)
	if err != nil {
		t.Fatal(err)
	}
	catalog, err := storagebplusrootpage.Decode(plan.Images[7].Image)
	if err != nil {
		t.Fatal(err)
	}
	if newRoot.LeftPage != 1 || len(newRoot.Separators) != 1 || newRoot.Separators[0].RightPage != 12 || !bytes.Equal(newRoot.Separators[0].Key, []byte{1, 2}) || !catalog.Present || catalog.PageID != 13 {
		t.Fatalf("cascaded root mismatch: %+v %+v", newRoot, catalog)
	}
}

func TestAllocationFailuresReturnZeroPlanAndOnlyRequestedIDsMatter(t *testing.T) {
	snapshot := rootLeafSnapshot(t, 128, overflowEntries(), storagebplusleafpage.NoNextPage)
	for _, test := range []struct {
		name string
		ids  []int64
		want error
	}{
		{"missing", nil, ErrAllocationNeeded},
		{"invalid", []int64{-1}, ErrAllocationID},
		{"alias catalog", []int64{0}, ErrAllocationAlias},
		{"alias leaf", []int64{1}, ErrAllocationAlias},
		{"nonportable", []int64{int64(modelPortableID)}, ErrAllocationID},
	} {
		t.Run(test.name, func(t *testing.T) {
			plan, err := Upsert(snapshot, []byte("z"), bytes.Repeat([]byte{3}, 30), test.ids)
			if !errors.Is(err, test.want) || !isZeroPlan(plan) {
				t.Fatalf("plan=%+v err=%v want %v", plan, err, test.want)
			}
		})
	}
	fit := rootLeafSnapshot(t, 512, []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("x")}}, storagebplusleafpage.NoNextPage)
	plan, err := Upsert(fit, []byte("b"), []byte("y"), []int64{-1, 0})
	if err != nil || plan.Allocations != 0 {
		t.Fatalf("unused malformed IDs were checked: plan=%+v err=%v", plan, err)
	}
	duplicateAllocation := rootLeafSnapshot(t, 128, overflowEntries(), storagebplusleafpage.NoNextPage)
	plan, err = Upsert(duplicateAllocation, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10, 10})
	if !errors.Is(err, ErrAllocationAlias) || !isZeroPlan(plan) {
		t.Fatalf("repeated requested allocation: %+v %v", plan, err)
	}
}

func TestParentSplitRefusalIsPreserved(t *testing.T) {
	wideKey := bytes.Repeat([]byte("z"), 460)
	leaf := pageLeaf(t, 512, []storagebplusleafpage.Entry{{Key: wideKey, Value: nil}}, storagebplusleafpage.NoNextPage)
	parent := pageInternal(t, 512, 9, []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}})
	snapshot := storagebpluscataloglookup.Snapshot{
		CatalogID: 0, CatalogImage: rootCatalog(t, 512, 1),
		Path: storagebpluspointtraversal.Path{Ancestors: []storagebpluspointtraversal.Ancestor{{PageID: 1, Image: parent, ChildOrdinal: 1}}, LeafID: 2, Leaf: leaf},
	}
	plan, err := Upsert(snapshot, bytes.Repeat([]byte("x"), 300), nil, []int64{20, 21})
	if !errors.Is(err, storagebplusinternalinsert.ErrNoInternalSplit) || !isZeroPlan(plan) {
		t.Fatalf("parent split refusal: plan=%+v err=%v", plan, err)
	}
}

func TestSplitLinkRefusalIsPreservedForRequestedPage(t *testing.T) {
	snapshot := rootLeafSnapshot(t, 128, overflowEntries(), 10)
	plan, err := Upsert(snapshot, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10})
	if !errors.Is(err, storagebplusleafsplit.ErrSplitLink) || !isZeroPlan(plan) {
		t.Fatalf("split-link refusal: plan=%+v err=%v", plan, err)
	}
}

func TestLeafSplitAndNewRootAllocationFailuresArePreserved(t *testing.T) {
	snapshot := rootLeafSnapshot(t, 128, overflowEntries(), storagebplusleafpage.NoNextPage)
	for _, test := range []struct {
		name string
		ids  []int64
		want error
	}{
		{"new root missing", []int64{10}, ErrAllocationNeeded},
		{"new root invalid", []int64{10, -1}, ErrAllocationID},
		{"new root alias", []int64{10, 0}, ErrAllocationAlias},
	} {
		t.Run(test.name, func(t *testing.T) {
			plan, err := Upsert(snapshot, []byte("z"), bytes.Repeat([]byte{3}, 30), test.ids)
			if !errors.Is(err, test.want) || !isZeroPlan(plan) {
				t.Fatalf("plan=%+v err=%v want=%v", plan, err, test.want)
			}
		})
	}
	oversized := rootLeafSnapshot(t, 128, []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("v")}}, storagebplusleafpage.NoNextPage)
	plan, err := Upsert(oversized, bytes.Repeat([]byte("z"), 200), nil, []int64{-1})
	if !errors.Is(err, storagebplusleafsplit.ErrNoLeafSplit) || !isZeroPlan(plan) {
		t.Fatalf("unfeasible leaf split: %+v %v", plan, err)
	}
}

func TestPathAdmissionAndLowerCodecErrorsArePreserved(t *testing.T) {
	snapshot := oneLevelSnapshot(t, 512, []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 2}}, []storagebplusleafpage.Entry{{Key: []byte("x"), Value: []byte("old")}}, 2, 1)
	plan, err := Upsert(snapshot, []byte("a"), []byte("v"), nil)
	if !errors.Is(err, storagebpluspathadmission.ErrPathRange) || !isZeroPlan(plan) {
		t.Fatalf("path admission refusal: %+v %v", plan, err)
	}
	bad := snapshot
	bad.Path.Leaf = []byte{0}
	plan, err = Upsert(bad, []byte("x"), []byte("v"), nil)
	if err == nil || !isZeroPlan(plan) {
		t.Fatalf("leaf codec refusal was not preserved: %+v %v", plan, err)
	}
}

func TestInputsAndOutputsAreDetached(t *testing.T) {
	snapshot := rootLeafSnapshot(t, 512, []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("old")}}, storagebplusleafpage.NoNextPage)
	plan, err := Upsert(snapshot, []byte("b"), []byte("value"), nil)
	if err != nil {
		t.Fatal(err)
	}
	want := append([]byte(nil), plan.Images[0].Image...)
	snapshot.Path.Leaf[0] ^= 0xff
	if !bytes.Equal(plan.Images[0].Image, want) {
		t.Fatal("plan aliases source snapshot")
	}
	sourceAfter := append([]byte(nil), snapshot.Path.Leaf...)
	plan.Images[0].Image[0] ^= 0xff
	if !bytes.Equal(snapshot.Path.Leaf, sourceAfter) {
		t.Fatal("output mutation reached caller-owned source")
	}
}

func TestNewRootCodecRefusalReturnsZeroPlan(t *testing.T) {
	low := bytes.Repeat([]byte("a"), 15)
	high := bytes.Repeat([]byte("z"), 15)
	snapshot := rootLeafSnapshot(t, 64, []storagebplusleafpage.Entry{{Key: high}}, storagebplusleafpage.NoNextPage)
	before := cloneSnapshot(snapshot)
	plan, err := Upsert(snapshot, low, nil, []int64{10, 11})
	if !errors.Is(err, storageslottedpage.ErrPageFull) || !isZeroPlan(plan) {
		t.Fatalf("new root codec refusal: plan=%+v err=%v", plan, err)
	}
	if !reflect.DeepEqual(snapshot, before) {
		t.Fatal("failed new-root encoding mutated input")
	}
}

func TestDepthCeilingCheckedBeforeRootAllocation(t *testing.T) {
	const ancestors = storagebpluspointtraversal.MaxTraversalPages - 1
	path := make([]storagebpluspointtraversal.Ancestor, ancestors)
	for level := 0; level < ancestors; level++ {
		id := int64(level + 1)
		nextID := int64(level + 2)
		if level == ancestors-1 {
			nextID = ancestors + 1
		}
		path[level] = storagebpluspointtraversal.Ancestor{PageID: id, Image: fullInternal(t, byte(level), 500, nextID), ChildOrdinal: 4}
	}
	leafID := int64(ancestors + 1)
	snapshot := storagebpluscataloglookup.Snapshot{CatalogID: 0, CatalogImage: rootCatalog(t, 128, 1), Path: storagebpluspointtraversal.Path{Ancestors: path, LeafID: leafID, Leaf: pageLeaf(t, 128, []storagebplusleafpage.Entry{{Key: []byte{255, 0}, Value: bytes.Repeat([]byte{1}, 14)}, {Key: []byte{255, 1}, Value: bytes.Repeat([]byte{2}, 14)}}, storagebplusleafpage.NoNextPage)}}
	allocations := make([]int64, ancestors+1)
	for i := range allocations {
		allocations[i] = int64(1000 + i)
	}
	plan, err := Upsert(snapshot, []byte{255, 2}, bytes.Repeat([]byte{3}, 30), allocations)
	if !errors.Is(err, ErrTreeDepth) || !isZeroPlan(plan) {
		t.Fatalf("depth precedence: plan=%+v err=%v", plan, err)
	}
}

func TestPlansMatchIndependentLeafEditForFiniteKeys(t *testing.T) {
	for _, width := range []int64{128, 256, 512} {
		for mask := 0; mask < 16; mask++ {
			entries := make([]storagebplusleafpage.Entry, 0, 4)
			for i := 0; i < 4; i++ {
				if mask&(1<<i) != 0 {
					entries = append(entries, storagebplusleafpage.Entry{Key: []byte{byte('a' + i*2)}, Value: []byte{byte(i)}})
				}
			}
			for _, key := range []byte{'a', 'b', 'd', 'g', 'h'} {
				snapshot := rootLeafSnapshot(t, width, entries, storagebplusleafpage.NoNextPage)
				plan, err := Upsert(snapshot, []byte{key}, []byte("v"), nil)
				if err != nil {
					t.Fatalf("width=%d mask=%x key=%q: %v", width, mask, key, err)
				}
				model := append([]storagebplusleafpage.Entry(nil), entries...)
				idx := sort.Search(len(model), func(i int) bool { return bytes.Compare(model[i].Key, []byte{key}) >= 0 })
				if idx < len(model) && bytes.Equal(model[idx].Key, []byte{key}) {
					model[idx].Value = []byte("v")
				} else {
					model = append(model, storagebplusleafpage.Entry{})
					copy(model[idx+1:], model[idx:])
					model[idx] = storagebplusleafpage.Entry{Key: []byte{key}, Value: []byte("v")}
				}
				want := pageLeaf(t, width, model, storagebplusleafpage.NoNextPage)
				if len(plan.Images) != 1 || plan.Images[0].PageID != 1 || !bytes.Equal(plan.Images[0].Image, want) {
					t.Fatalf("finite image mismatch: width=%d mask=%x key=%q plan=%+v", width, mask, key, plan)
				}
			}
		}
	}
}

func FuzzPropagationMatchesLeafModel(f *testing.F) {
	f.Add([]byte("ace"), []byte("b"), []byte("value"))
	f.Add([]byte{}, []byte{}, []byte{})
	f.Add([]byte{0, 2, 255}, []byte{1}, []byte{0, 255})
	f.Fuzz(func(t *testing.T, raw, key, value []byte) {
		if len(raw) > 8 || len(key) > 4 || len(value) > 8 {
			t.Skip()
		}
		keys := append([]byte(nil), raw...)
		sort.Slice(keys, func(i, j int) bool { return keys[i] < keys[j] })
		entries := make([]storagebplusleafpage.Entry, 0, len(keys))
		for i, k := range keys {
			if i == 0 || keys[i-1] != k {
				entries = append(entries, storagebplusleafpage.Entry{Key: []byte{k}, Value: []byte{byte(i)}})
			}
		}
		snapshot := rootLeafSnapshot(t, 512, entries, storagebplusleafpage.NoNextPage)
		plan, err := Upsert(snapshot, key, value, nil)
		if err != nil {
			t.Fatalf("bounded root-leaf edit refused: %v", err)
		}
		model := append([]storagebplusleafpage.Entry(nil), entries...)
		idx := sort.Search(len(model), func(i int) bool { return bytes.Compare(model[i].Key, key) >= 0 })
		if idx < len(model) && bytes.Equal(model[idx].Key, key) {
			model[idx].Value = append([]byte(nil), value...)
		} else {
			model = append(model, storagebplusleafpage.Entry{})
			copy(model[idx+1:], model[idx:])
			model[idx] = storagebplusleafpage.Entry{Key: append([]byte(nil), key...), Value: append([]byte(nil), value...)}
		}
		want, err := storagebplusleafpage.Encode(512, storagebplusleafpage.Leaf{Entries: model, NextPage: storagebplusleafpage.NoNextPage})
		if err != nil {
			t.Fatal(err)
		}
		if plan.RootID != 1 || plan.Allocations != 0 || len(plan.Images) != 1 || plan.Images[0].PageID != 1 || !bytes.Equal(plan.Images[0].Image, want) {
			t.Fatalf("leaf model mismatch: %+v", plan)
		}
	})
}

func TestNoPartialImagesOnParentRefusal(t *testing.T) {
	seps := make([]storagebplusinternalpage.Separator, 4)
	for i, b := range []byte{'a', 'd', 'g', 'j'} {
		seps[i] = storagebplusinternalpage.Separator{Key: []byte{b}, RightPage: int64(i + 2)}
	}
	seps[3].RightPage = 2
	snapshot := oneLevelSnapshot(t, 128, seps, overflowEntries(), 2, 4)
	plan, err := Upsert(snapshot, []byte("z"), bytes.Repeat([]byte{3}, 30), []int64{10})
	if !errors.Is(err, ErrAllocationNeeded) || !isZeroPlan(plan) {
		t.Fatalf("expected missing parent allocation with zero plan, got %+v %v", plan, err)
	}
}
