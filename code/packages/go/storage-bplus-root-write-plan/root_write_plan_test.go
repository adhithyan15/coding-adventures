package storagebplusrootwriteplan

import (
	"bytes"
	"errors"
	"testing"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafsplit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-split"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func TestSeedBuildsLeafThenCatalogImages(t *testing.T) {
	plan, err := Seed(128, 5, 9)
	if err != nil {
		t.Fatal(err)
	}
	if plan.RootID != 9 || len(plan.Images) != 2 {
		t.Fatalf("seed plan shape: %#v", plan)
	}
	if plan.Images[0].PageID != 9 || plan.Images[1].PageID != 5 {
		t.Fatalf("seed image order: %#v", plan.Images)
	}
	leaf, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	if err != nil || leaf.NextPage != storagebplusleafpage.NoNextPage || len(leaf.Entries) != 0 {
		t.Fatalf("seed leaf: %#v %v", leaf, err)
	}
	wantLeaf, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil || !bytes.Equal(plan.Images[0].Image, wantLeaf) {
		t.Fatalf("seed leaf bytes differ: %v", err)
	}
	wantCatalog, err := storagebplusrootpage.Encode(128, 9)
	if err != nil || !bytes.Equal(plan.Images[1].Image, wantCatalog) {
		t.Fatalf("seed catalog bytes differ: %v", err)
	}
	root, err := storagebplusrootpage.Decode(plan.Images[1].Image)
	if err != nil || root != (storagebplusrootpage.Root{Present: true, PageID: 9}) {
		t.Fatalf("seed catalog: %#v %v", root, err)
	}
	zeroRoot, err := Seed(128, 1, 0)
	if err != nil || zeroRoot.RootID != 0 || len(zeroRoot.Images) != 2 {
		t.Fatalf("zero-page root was confused with vacancy: %#v %v", zeroRoot, err)
	}
	zeroCatalog, err := storagebplusrootpage.Decode(zeroRoot.Images[1].Image)
	if err != nil || zeroCatalog != (storagebplusrootpage.Root{Present: true, PageID: 0}) {
		t.Fatalf("zero-page root catalog: %#v %v", zeroCatalog, err)
	}
}

func TestSeedIDPrecedenceAndAliases(t *testing.T) {
	if plan, err := Seed(31, -1, 7); !errors.Is(err, ErrPageID) || !zeroPlan(plan) {
		t.Fatalf("ID must precede width: %#v %v", plan, err)
	}
	if plan, err := Seed(31, 1, 1); !errors.Is(err, ErrPageAlias) || !zeroPlan(plan) {
		t.Fatalf("alias must precede width: %#v %v", plan, err)
	}
	if plan, err := Seed(31, 1, 2); !errors.Is(err, storagebplusleafpage.ErrLeafWidth) || !zeroPlan(plan) {
		t.Fatalf("lower width: %#v %v", plan, err)
	}
	for _, ids := range [][2]int64{{-1, 2}, {1, -1}, {9_007_199_254_740_991, 2}, {2, 9_007_199_254_740_991}} {
		if plan, err := Seed(64, ids[0], ids[1]); !errors.Is(err, ErrPageID) || !zeroPlan(plan) {
			t.Fatalf("bad IDs %v: %#v %v", ids, plan, err)
		}
	}
}

func TestUpsertFittingPlanUsesExistingRootAndIgnoresUnusedDestinations(t *testing.T) {
	const width = 128
	catalog, err := storagebplusrootpage.Encode(width, 7)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("b"), Value: []byte("old")}}})
	if err != nil {
		t.Fatal(err)
	}
	plan, err := Upsert(catalog, root, []byte("a"), []byte("new"), Destinations{Catalog: 5, RightLeaf: -1, NewRoot: -1})
	if err != nil {
		t.Fatal(err)
	}
	if plan.RootID != 7 || len(plan.Images) != 1 || plan.Images[0].PageID != 7 {
		t.Fatalf("fitting plan shape: %#v", plan)
	}
	got, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	want := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("new")}, {Key: []byte("b"), Value: []byte("old")}}}
	if err != nil {
		t.Fatal(err)
	}
	compareLeaf(t, got, want)
	wantBytes, err := storagebplusleafpage.Encode(width, want)
	if err != nil || !bytes.Equal(plan.Images[0].Image, wantBytes) {
		t.Fatalf("fitting image bytes differ: %v", err)
	}
}

func TestUpsertSplitReturnsFourOrderedImagesAndSwitchesCatalog(t *testing.T) {
	const width = 128
	catalog, err := storagebplusrootpage.Encode(width, 7)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)},
		{Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}})
	if err != nil {
		t.Fatal(err)
	}
	value := bytes.Repeat([]byte{0x22}, 50)
	plan, err := Upsert(catalog, root, []byte("a"), value, Destinations{Catalog: 5, RightLeaf: 8, NewRoot: 11})
	if err != nil {
		t.Fatal(err)
	}
	if plan.RootID != 11 || len(plan.Images) != 4 {
		t.Fatalf("split plan shape: %#v", plan)
	}
	wantIDs := []int64{7, 8, 11, 5}
	for i, id := range wantIDs {
		if plan.Images[i].PageID != id {
			t.Fatalf("image %d ID=%d want %d", i, plan.Images[i].PageID, id)
		}
	}
	left, err := storagebplusleafpage.Decode(plan.Images[0].Image)
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Decode(plan.Images[1].Image)
	if err != nil {
		t.Fatal(err)
	}
	if left.NextPage != 8 || right.NextPage != storagebplusleafpage.NoNextPage {
		t.Fatalf("split links: %d, %d", left.NextPage, right.NextPage)
	}
	edited := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: value}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}}
	wantSplit, err := storagebplusleafsplit.Split(width, edited, 8)
	if err != nil || !bytes.Equal(plan.Images[0].Image, wantSplit.Left) || !bytes.Equal(plan.Images[1].Image, wantSplit.Right) {
		t.Fatalf("leaf images differ from exact split plan: %v", err)
	}
	all := append(append([]storagebplusleafpage.Entry(nil), left.Entries...), right.Entries...)
	compareLeaf(t, storagebplusleafpage.Leaf{NextPage: right.NextPage, Entries: all}, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: value}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}})
	if len(right.Entries) == 0 {
		t.Fatal("split has no right-side separator")
	}
	internal, err := storagebplusinternalpage.Decode(plan.Images[2].Image)
	if err != nil {
		t.Fatal(err)
	}
	if internal.LeftPage != 7 || len(internal.Separators) != 1 || internal.Separators[0].RightPage != 8 || !bytes.Equal(internal.Separators[0].Key, right.Entries[0].Key) {
		t.Fatalf("new root routes: %#v", internal)
	}
	wantInternal, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{LeftPage: 7, Separators: []storagebplusinternalpage.Separator{{Key: wantSplit.Separator, RightPage: 8}}})
	if err != nil || !bytes.Equal(plan.Images[2].Image, wantInternal) {
		t.Fatalf("new internal bytes differ: %v", err)
	}
	wantCatalog, err := storagebplusrootpage.Encode(width, 11)
	if err != nil || !bytes.Equal(plan.Images[3].Image, wantCatalog) {
		t.Fatalf("new catalog bytes differ: %v", err)
	}
	newCatalog, err := storagebplusrootpage.Decode(plan.Images[3].Image)
	if err != nil || newCatalog != (storagebplusrootpage.Root{Present: true, PageID: 11}) {
		t.Fatalf("catalog did not switch to new root: %#v %v", newCatalog, err)
	}
	for i := range plan.Images {
		before := make([][]byte, len(plan.Images))
		for j := range plan.Images {
			before[j] = append([]byte(nil), plan.Images[j].Image...)
		}
		plan.Images[i].Image[0] ^= 0xff
		for j := range plan.Images {
			if j != i && !bytes.Equal(plan.Images[j].Image, before[j]) {
				t.Fatalf("images %d and %d alias", i, j)
			}
		}
		plan.Images[i].Image[0] ^= 0xff
	}
}

func TestUpsertErrorPrecedenceAndZeroPlan(t *testing.T) {
	bad := make([]byte, 32)
	bad[0] = 1
	if plan, err := Upsert(bad, nil, nil, nil, Destinations{Catalog: -1}); !errors.Is(err, storagerecordframe.ErrMagic) || !zeroPlan(plan) {
		t.Fatalf("catalog lower error precedence: %#v %v", plan, err)
	}
	vacant := make([]byte, 64)
	if plan, err := Upsert(vacant, make([]byte, 32), nil, nil, Destinations{Catalog: -1}); !errors.Is(err, ErrRootMissing) || !zeroPlan(plan) {
		t.Fatalf("vacant catalog precedence: %#v %v", plan, err)
	}
	catalog, err := storagebplusrootpage.Encode(64, 7)
	if err != nil {
		t.Fatal(err)
	}
	if plan, err := Upsert(catalog, make([]byte, 32), nil, nil, Destinations{Catalog: -1}); !errors.Is(err, ErrPageID) || !zeroPlan(plan) {
		t.Fatalf("destination ID precedes width: %#v %v", plan, err)
	}
	if plan, err := Upsert(catalog, make([]byte, 32), nil, nil, Destinations{Catalog: 7}); !errors.Is(err, ErrPageAlias) || !zeroPlan(plan) {
		t.Fatalf("catalog/root alias precedes width: %#v %v", plan, err)
	}
	if plan, err := Upsert(catalog, make([]byte, 32), nil, nil, Destinations{Catalog: 5}); !errors.Is(err, ErrImageWidth) || !zeroPlan(plan) {
		t.Fatalf("image width: %#v %v", plan, err)
	}
	badRoot := make([]byte, 64)
	badRoot[0] = 1
	if plan, err := Upsert(catalog, badRoot, nil, nil, Destinations{Catalog: 5}); !errors.Is(err, storageslottedpage.ErrPageMagic) || !zeroPlan(plan) {
		t.Fatalf("root decode error was not preserved: %#v %v", plan, err)
	}
	linked, err := storagebplusleafpage.Encode(64, storagebplusleafpage.Leaf{NextPage: 4})
	if err != nil {
		t.Fatal(err)
	}
	catalog, err = storagebplusrootpage.Encode(64, 7)
	if err != nil {
		t.Fatal(err)
	}
	if plan, err := Upsert(catalog, linked, []byte("a"), []byte("v"), Destinations{Catalog: 5}); !errors.Is(err, ErrRootIsLinked) || !zeroPlan(plan) {
		t.Fatalf("linked root: %#v %v", plan, err)
	}
}

func TestUpsertSplitPageIDPrecedenceAndAliases(t *testing.T) {
	catalog, err := storagebplusrootpage.Encode(128, 7)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}})
	if err != nil {
		t.Fatal(err)
	}
	value := bytes.Repeat([]byte{0x22}, 50)
	if plan, err := Upsert(catalog, root, []byte("a"), value, Destinations{Catalog: 5, RightLeaf: -1, NewRoot: -1}); !errors.Is(err, storagebplusleafsplit.ErrSplitLink) || !zeroPlan(plan) {
		t.Fatalf("split link precedes new root ID: %#v %v", plan, err)
	}
	if plan, err := Upsert(catalog, root, []byte("a"), value, Destinations{Catalog: 5, RightLeaf: 8, NewRoot: -1}); !errors.Is(err, ErrPageID) || !zeroPlan(plan) {
		t.Fatalf("new root ID: %#v %v", plan, err)
	}
	for _, destinations := range []Destinations{
		{Catalog: 5, RightLeaf: 7, NewRoot: 11},
		{Catalog: 8, RightLeaf: 8, NewRoot: 11},
		{Catalog: 5, RightLeaf: 8, NewRoot: 8},
		{Catalog: 5, RightLeaf: 8, NewRoot: 7},
	} {
		if plan, err := Upsert(catalog, root, []byte("a"), value, destinations); !errors.Is(err, ErrPageAlias) || !zeroPlan(plan) {
			t.Fatalf("alias %v: %#v %v", destinations, plan, err)
		}
	}
}

func TestOutputImagesAreDetached(t *testing.T) {
	seed, err := Seed(128, 5, 7)
	if err != nil {
		t.Fatal(err)
	}
	seedFirst := append([]byte(nil), seed.Images[0].Image...)
	seed.Images[0].Image[0] ^= 0xff
	if !bytes.Equal(seed.Images[1].Image, mustRootPage(t, 128, 7)) || bytes.Equal(seed.Images[0].Image, seedFirst) {
		t.Fatal("seed images alias or are not owned")
	}
	catalog, err := storagebplusrootpage.Encode(128, 7)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	plan, err := Upsert(catalog, root, []byte("a"), []byte("v"), Destinations{Catalog: 5})
	if err != nil {
		t.Fatal(err)
	}
	original := append([]byte(nil), plan.Images[0].Image...)
	plan.Images[0].Image[0] ^= 0xff
	if bytes.Equal(plan.Images[0].Image, original) {
		t.Fatal("plan image did not own its bytes")
	}
}

func TestPlanPublicationCatalogSwitchWitness(t *testing.T) {
	catalog, err := storagebplusrootpage.Encode(128, 7)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}})
	if err != nil {
		t.Fatal(err)
	}
	plan, err := Upsert(catalog, root, []byte("a"), bytes.Repeat([]byte{0x22}, 50), Destinations{Catalog: 5, RightLeaf: 8, NewRoot: 11})
	if err != nil {
		t.Fatal(err)
	}
	got, err := storagebplusrootpage.Decode(plan.Images[3].Image)
	if err != nil || !got.Present || got.PageID != plan.RootID {
		t.Fatalf("catalog is not switched to planned root: %#v %v", got, err)
	}
}

func TestSplitRejectsAliasedDestinationWitness(t *testing.T) {
	catalog, err := storagebplusrootpage.Encode(128, 7)
	if err != nil {
		t.Fatal(err)
	}
	root, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}})
	if err != nil {
		t.Fatal(err)
	}
	plan, err := Upsert(catalog, root, []byte("a"), bytes.Repeat([]byte{0x22}, 50), Destinations{Catalog: 5, RightLeaf: 7, NewRoot: 11})
	if !errors.Is(err, ErrPageAlias) || !zeroPlan(plan) {
		t.Fatalf("split accepted a page alias: %#v %v", plan, err)
	}
}

func FuzzRootWritePlan(f *testing.F) {
	f.Add([]byte("a"), []byte("v"), int64(2), int64(3), int64(4))
	f.Add([]byte("a"), bytes.Repeat([]byte{0x55}, 50), int64(2), int64(3), int64(4))
	f.Add([]byte("b"), bytes.Repeat([]byte{0x66}, 20), int64(7), int64(3), int64(4))
	f.Fuzz(func(t *testing.T, key, value []byte, catalogDest, right, newRoot int64) {
		if len(key) > 16 || len(value) > 64 {
			t.Skip()
		}
		const width = 128
		catalog, err := storagebplusrootpage.Encode(width, 7)
		if err != nil {
			t.Fatal(err)
		}
		root, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
			{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
		}})
		if err != nil {
			t.Fatal(err)
		}
		ids := Destinations{Catalog: 5 + int64(uint64(catalogDest)%1000), RightLeaf: int64(uint64(right) % 1000), NewRoot: int64(uint64(newRoot) % 1000)}
		if ids.Catalog == 7 {
			ids.Catalog = 1005
		}
		want := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{
			{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
		}}
		insertAt := 0
		for insertAt < len(want.Entries) && bytes.Compare(want.Entries[insertAt].Key, key) < 0 {
			insertAt++
		}
		if insertAt < len(want.Entries) && bytes.Equal(want.Entries[insertAt].Key, key) {
			want.Entries[insertAt].Value = append([]byte(nil), value...)
		} else {
			want.Entries = append(want.Entries, storagebplusleafpage.Entry{})
			copy(want.Entries[insertAt+1:], want.Entries[insertAt:])
			want.Entries[insertAt] = storagebplusleafpage.Entry{Key: append([]byte(nil), key...), Value: append([]byte(nil), value...)}
		}
		plan, err := Upsert(catalog, root, key, value, ids)
		if err != nil {
			if len(plan.Images) != 0 || plan.RootID != 0 {
				t.Fatal("refusal returned partial plan")
			}
			if !errors.Is(err, storagebplusleafsplit.ErrNoLeafSplit) && !errors.Is(err, ErrPageAlias) {
				t.Fatalf("unexpected bounded-input refusal: %v", err)
			}
			return
		}
		if plan.RootID == 7 {
			if len(plan.Images) != 1 || plan.Images[0].PageID != 7 {
				t.Fatalf("one-page plan shape: %#v", plan)
			}
			wantBytes, modelErr := storagebplusleafpage.Encode(int64(width), want)
			if modelErr != nil || !bytes.Equal(plan.Images[0].Image, wantBytes) {
				t.Fatalf("single page differs from model: %v", modelErr)
			}
			got, decodeErr := storagebplusleafpage.Decode(plan.Images[0].Image)
			if decodeErr != nil {
				t.Fatal(decodeErr)
			}
			compareLeaf(t, got, want)
			return
		}
		if len(plan.Images) != 4 {
			t.Fatalf("split plan shape: %#v", plan)
		}
		left, err := storagebplusleafpage.Decode(plan.Images[0].Image)
		if err != nil {
			t.Fatal(err)
		}
		rightLeaf, err := storagebplusleafpage.Decode(plan.Images[1].Image)
		if err != nil {
			t.Fatal(err)
		}
		combined := append(append([]storagebplusleafpage.Entry(nil), left.Entries...), rightLeaf.Entries...)
		compareLeaf(t, storagebplusleafpage.Leaf{NextPage: rightLeaf.NextPage, Entries: combined}, want)
		if len(rightLeaf.Entries) == 0 || left.NextPage != ids.RightLeaf || !bytes.Equal(plan.Images[2].Image[:4], []byte("DBSP")) {
			t.Fatal("split plan omitted its right page, link, or full image")
		}
		boundary := len(left.Entries)
		wantLeft := storagebplusleafpage.Leaf{NextPage: ids.RightLeaf, Entries: want.Entries[:boundary]}
		wantRight := storagebplusleafpage.Leaf{NextPage: want.NextPage, Entries: want.Entries[boundary:]}
		leftBytes, err := storagebplusleafpage.Encode(width, wantLeft)
		if err != nil || !bytes.Equal(plan.Images[0].Image, leftBytes) {
			t.Fatalf("split left image differs: %v", err)
		}
		rightBytes, err := storagebplusleafpage.Encode(width, wantRight)
		if err != nil || !bytes.Equal(plan.Images[1].Image, rightBytes) {
			t.Fatalf("split right image differs: %v", err)
		}
		if plan.Images[0].PageID != 7 || plan.Images[1].PageID != ids.RightLeaf || plan.Images[2].PageID != ids.NewRoot || plan.Images[3].PageID != ids.Catalog {
			t.Fatalf("split image identities differ: %#v", plan.Images)
		}
		wantInternal, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{
			LeftPage: 7, Separators: []storagebplusinternalpage.Separator{{Key: rightLeaf.Entries[0].Key, RightPage: ids.RightLeaf}},
		})
		if err != nil || !bytes.Equal(plan.Images[2].Image, wantInternal) {
			t.Fatalf("internal root image differs: %v", err)
		}
		catalogAfter, err := storagebplusrootpage.Decode(plan.Images[3].Image)
		if err != nil || catalogAfter.PageID != plan.RootID {
			t.Fatalf("catalog root mismatch: %#v %v", catalogAfter, err)
		}
		newInternal, err := storagebplusinternalpage.Decode(plan.Images[2].Image)
		if err != nil || len(newInternal.Separators) != 1 || newInternal.LeftPage != 7 {
			t.Fatalf("internal root mismatch: %#v %v", newInternal, err)
		}
	})
}

func mustRootPage(t *testing.T, width int64, rootID int64) []byte {
	t.Helper()
	page, err := storagebplusrootpage.Encode(width, rootID)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func zeroPlan(plan Plan) bool { return plan.RootID == 0 && plan.Images == nil }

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
