package storagebplusleafupsert

import (
	"bytes"
	"errors"
	"testing"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafsplit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-split"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

func TestPlanUpsertFittingEditIgnoresUnusedRightPage(t *testing.T) {
	base := storagebplusleafpage.Leaf{NextPage: 9, Entries: []storagebplusleafpage.Entry{{Key: []byte("b"), Value: []byte("old")}}}
	page, err := storagebplusleafpage.Encode(128, base)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := PlanUpsert(page, []byte("a"), []byte("new"), -1)
	if err != nil {
		t.Fatalf("fitting edit was refused due to unused right ID: %v", err)
	}
	if len(plan.Left) != len(page) || plan.Right != nil || plan.Separator != nil {
		t.Fatalf("fitting edit did not return exactly one page: %#v", plan)
	}
	want := storagebplusleafpage.Leaf{NextPage: 9, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: []byte("new")}, {Key: []byte("b"), Value: []byte("old")}}}
	expected, err := modelEncode(len(page), want)
	if err != nil || !bytes.Equal(plan.Left, expected) {
		t.Fatalf("fitting bytes differ from model: %v", err)
	}
}

func TestPlanUpsertSplitUsesEditedEntries(t *testing.T) {
	base := storagebplusleafpage.Leaf{NextPage: 41, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)},
		{Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}}
	page, err := storagebplusleafpage.Encode(128, base)
	if err != nil {
		t.Fatal(err)
	}
	value := bytes.Repeat([]byte{0x22}, 50)
	plan, err := PlanUpsert(page, []byte("a"), value, 77)
	if err != nil {
		t.Fatalf("replacement did not trigger expected split: %v", err)
	}
	if len(plan.Left) != len(page) || len(plan.Right) != len(page) || len(plan.Separator) == 0 {
		t.Fatalf("replacement did not trigger expected split: got %#v", plan)
	}
	left, err := storagebplusleafpage.Decode(plan.Left)
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Decode(plan.Right)
	if err != nil {
		t.Fatal(err)
	}
	if left.NextPage != 77 || right.NextPage != 41 {
		t.Fatalf("split links differ: left=%d right=%d", left.NextPage, right.NextPage)
	}
	if !bytes.Equal(plan.Separator, right.Entries[0].Key) {
		t.Fatalf("promoted key is not first right key: %x", plan.Separator)
	}
	all := append(append([]storagebplusleafpage.Entry(nil), left.Entries...), right.Entries...)
	want := storagebplusleafpage.Leaf{NextPage: 41, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: value}, {Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)}}}
	compareLeaf(t, storagebplusleafpage.Leaf{NextPage: right.NextPage, Entries: all}, want)
	if bytes.Equal(plan.Left, page) || bytes.Equal(plan.Right, page) {
		t.Fatal("split returned source image")
	}
}

func TestPlanUpsertOversizedReplacementUsesSplitRefusal(t *testing.T) {
	base := storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("a"), Value: bytes.Repeat([]byte{0x33}, 40)}}}
	page, err := storagebplusleafpage.Encode(100, base)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := PlanUpsert(page, []byte("a"), bytes.Repeat([]byte{0x44}, 55), 8)
	if !errors.Is(err, storagebplusleafsplit.ErrNoLeafSplit) || !isZeroPlan(plan) {
		t.Fatalf("oversized replacement: %#v %v", plan, err)
	}
}

func TestPlanUpsertSplitValidatesRightLinkOnlyAfterOverflow(t *testing.T) {
	page, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: 41, Entries: []storagebplusleafpage.Entry{
		{Key: []byte("a"), Value: bytes.Repeat([]byte{0x11}, 20)},
		{Key: []byte("b"), Value: bytes.Repeat([]byte{0x33}, 20)},
	}})
	if err != nil {
		t.Fatal(err)
	}
	plan, err := PlanUpsert(page, []byte("a"), bytes.Repeat([]byte{0x22}, 50), -1)
	if !errors.Is(err, storagebplusleafsplit.ErrSplitLink) || !isZeroPlan(plan) {
		t.Fatalf("overflowing edit did not preserve split-link refusal: %#v %v", plan, err)
	}
}

func TestPlanUpsertPreservesExactNonCapacityErrors(t *testing.T) {
	bad := make([]byte, 64)
	plan, err := PlanUpsert(bad, []byte("k"), []byte("v"), -1)
	if !errors.Is(err, storageslottedpage.ErrPageMagic) || !isZeroPlan(plan) {
		t.Fatalf("decode precedence: %#v %v", plan, err)
	}
	page, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: 5})
	if err != nil {
		t.Fatal(err)
	}
	plan, err = PlanUpsert(page, []byte("k"), []byte("v"), -1)
	if err != nil || len(plan.Left) != 128 || plan.Right != nil || plan.Separator != nil {
		t.Fatalf("unused invalid right ID: %#v %v", plan, err)
	}
}

func TestPlanUpsertInputAndResultOwnership(t *testing.T) {
	page, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: 4})
	if err != nil {
		t.Fatal(err)
	}
	before := append([]byte(nil), page...)
	key, value := []byte("a"), []byte("v")
	plan, err := PlanUpsert(page, key, value, -1)
	if err != nil {
		t.Fatal(err)
	}
	key[0], value[0] = 'x', 'x'
	if !bytes.Equal(page, before) {
		t.Fatal("input page was mutated")
	}
	decoded, err := storagebplusleafpage.Decode(plan.Left)
	if err != nil {
		t.Fatal(err)
	}
	if string(decoded.Entries[0].Key) != "a" || string(decoded.Entries[0].Value) != "v" {
		t.Fatal("result aliases caller key or value")
	}
}

func FuzzPlanUpsertMatchesEditedModel(f *testing.F) {
	f.Add([]byte("a"), []byte("short"), int64(-1))
	f.Add([]byte("z"), bytes.Repeat([]byte{0x6a}, 24), int64(90))
	f.Add([]byte("m"), bytes.Repeat([]byte{0x7b}, 32), int64(91))
	f.Fuzz(func(t *testing.T, key, value []byte, right int64) {
		if len(key) > 8 || len(value) > 32 {
			t.Skip()
		}
		pageWidth := 128
		base := storagebplusleafpage.Leaf{NextPage: 41, Entries: []storagebplusleafpage.Entry{
			{Key: []byte("b"), Value: bytes.Repeat([]byte{0x11}, 8)},
			{Key: []byte("t"), Value: bytes.Repeat([]byte{0x22}, 8)},
		}}
		page, err := storagebplusleafpage.Encode(int64(pageWidth), base)
		if err != nil {
			t.Fatal(err)
		}
		want := cloneLeaf(base)
		index := 0
		for index < len(want.Entries) && bytes.Compare(want.Entries[index].Key, key) < 0 {
			index++
		}
		if index < len(want.Entries) && bytes.Equal(want.Entries[index].Key, key) {
			want.Entries[index].Value = append([]byte(nil), value...)
		} else {
			want.Entries = append(want.Entries, storagebplusleafpage.Entry{})
			copy(want.Entries[index+1:], want.Entries[index:])
			want.Entries[index] = storagebplusleafpage.Entry{Key: append([]byte(nil), key...), Value: append([]byte(nil), value...)}
		}
		rightPage := int64(uint64(right) % 100_000)
		if rightPage == want.NextPage {
			rightPage++
		}
		plan, err := PlanUpsert(page, key, value, rightPage)
		if err != nil {
			if errors.Is(err, storageslottedpage.ErrPageFull) || errors.Is(err, storagebplusleafpage.ErrLeafWidth) {
				return
			}
			t.Fatal(err)
		}
		if len(plan.Right) == 0 {
			expected, modelErr := modelEncode(pageWidth, want)
			if modelErr != nil || !bytes.Equal(plan.Left, expected) || plan.Separator != nil {
				t.Fatalf("single-page plan differs from model: %v", modelErr)
			}
			got, err := storagebplusleafpage.Decode(plan.Left)
			if err != nil {
				t.Fatal(err)
			}
			compareLeaf(t, got, want)
			return
		}
		left, err := storagebplusleafpage.Decode(plan.Left)
		if err != nil {
			t.Fatal(err)
		}
		rightLeaf, err := storagebplusleafpage.Decode(plan.Right)
		if err != nil {
			t.Fatal(err)
		}
		combined := cloneLeaf(left)
		combined.NextPage = rightLeaf.NextPage
		combined.Entries = append(combined.Entries, rightLeaf.Entries...)
		compareLeaf(t, combined, want)
		if left.NextPage != rightPage || !bytes.Equal(plan.Separator, rightLeaf.Entries[0].Key) {
			t.Fatal("split plan links or separator differ")
		}
	})
}

func cloneLeaf(leaf storagebplusleafpage.Leaf) storagebplusleafpage.Leaf {
	out := storagebplusleafpage.Leaf{NextPage: leaf.NextPage, Entries: make([]storagebplusleafpage.Entry, len(leaf.Entries))}
	for i, entry := range leaf.Entries {
		out.Entries[i] = storagebplusleafpage.Entry{Key: append([]byte(nil), entry.Key...), Value: append([]byte(nil), entry.Value...)}
	}
	return out
}

func TestPlanUpsertFittingRouteIsSinglePageControl(t *testing.T) {
	page, err := storagebplusleafpage.Encode(128, storagebplusleafpage.Leaf{NextPage: 6})
	if err != nil {
		t.Fatal(err)
	}
	plan, err := PlanUpsert(page, []byte("a"), []byte("b"), 7)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Left) != 128 || plan.Right != nil || plan.Separator != nil {
		t.Fatalf("fitting edit was not a one-page plan: %#v", plan)
	}
}

func isZeroPlan(plan storagebplusleafsplit.Result) bool {
	return plan.Left == nil && plan.Right == nil && plan.Separator == nil
}
