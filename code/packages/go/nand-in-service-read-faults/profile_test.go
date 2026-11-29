package nandinservicereadfaults

import (
	"math/rand"
	"reflect"
	"testing"
)

func TestGeometryAndZeroValue(t *testing.T) {
	var zero Profile
	if blocks, pages := zero.Geometry(); blocks != 0 || pages != 0 {
		t.Fatalf("zero geometry = %d/%d", blocks, pages)
	}
	if got := zero.UnavailableBlocks(); got == nil || len(got) != 0 {
		t.Fatalf("zero unavailable list = %#v; want detached empty slice", got)
	}
	if successor, err := zero.MarkUnavailable(0); err != ErrUnconfigured || !reflect.DeepEqual(successor, zero) {
		t.Fatalf("zero mark = %#v, %v; want unchanged zero and ErrUnconfigured", successor, err)
	}
	if err := zero.CheckRead(0, 0); err != ErrUnconfigured {
		t.Fatalf("zero read = %v; want ErrUnconfigured", err)
	}
}

func TestConstructorBoundsAndMaximumGeometry(t *testing.T) {
	for _, dimensions := range [][2]int{
		{0, 1}, {-1, 1}, {maxBlocks + 1, 1}, {1, 0}, {1, -1}, {1, maxPagesPerBlock + 1},
	} {
		profile, err := New(dimensions[0], dimensions[1])
		if err != ErrGeometry || !reflect.DeepEqual(profile, Profile{}) {
			t.Errorf("New(%d,%d) = %#v, %v; want zero and ErrGeometry", dimensions[0], dimensions[1], profile, err)
		}
	}
	profile, err := New(maxBlocks, maxPagesPerBlock)
	if err != nil {
		t.Fatalf("maximum geometry rejected: %v", err)
	}
	if blocks, pages := profile.Geometry(); blocks != maxBlocks || pages != maxPagesPerBlock {
		t.Fatalf("maximum geometry = %d/%d", blocks, pages)
	}
	if err := profile.CheckRead(maxBlocks-1, maxPagesPerBlock-1); err != nil {
		t.Fatalf("last maximum address rejected: %v", err)
	}
	profile, err = profile.MarkUnavailable(maxBlocks - 1)
	if err != nil || profile.CheckRead(maxBlocks-1, maxPagesPerBlock-1) != ErrBlockUnavailable {
		t.Fatalf("last maximum block mark/read = %v", err)
	}
}

func TestReadValidationPrecedenceAndUnavailableIdentity(t *testing.T) {
	profile, err := New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		block, page int
		want        error
	}{
		{-1, 2, ErrBlock}, {3, -1, ErrBlock},
		{0, -1, ErrPage}, {0, 2, ErrPage},
		{1, -1, ErrPage}, {1, 2, ErrPage},
		{1, 0, ErrBlockUnavailable}, {1, 1, ErrBlockUnavailable},
		{0, 0, nil}, {2, 1, nil},
	} {
		if got := profile.CheckRead(test.block, test.page); got != test.want {
			t.Errorf("CheckRead(%d,%d) = %v; want exact %v", test.block, test.page, got, test.want)
		}
	}
}

func TestMarkIsCopyOnWriteIdempotentAndSortedListDetached(t *testing.T) {
	original, err := New(5, 4)
	if err != nil {
		t.Fatal(err)
	}
	first, err := original.MarkUnavailable(4)
	if err != nil {
		t.Fatal(err)
	}
	second, err := first.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	retried, err := second.MarkUnavailable(4)
	if err != nil || !reflect.DeepEqual(retried.UnavailableBlocks(), []int{1, 4}) {
		t.Fatalf("idempotent retry = %v, %v", retried.UnavailableBlocks(), err)
	}
	if !reflect.DeepEqual(original.UnavailableBlocks(), []int{}) || !reflect.DeepEqual(first.UnavailableBlocks(), []int{4}) || !reflect.DeepEqual(second.UnavailableBlocks(), []int{1, 4}) {
		t.Fatal("marking a successor changed an earlier profile")
	}
	blocks := second.UnavailableBlocks()
	blocks[0] = 0
	if got := second.UnavailableBlocks(); !reflect.DeepEqual(got, []int{1, 4}) {
		t.Fatalf("mutating returned list changed profile: %v", got)
	}
	if blocks, pages := second.Geometry(); blocks != 5 || pages != 4 {
		t.Fatalf("successor lost geometry: %d/%d", blocks, pages)
	}
}

func TestMarkInvalidAddressPreservesProfileAndUsesExactError(t *testing.T) {
	profile, err := New(4, 3)
	if err != nil {
		t.Fatal(err)
	}
	for _, block := range []int{-1, 4, int(^uint(0) >> 1), -int(^uint(0)>>1) - 1} {
		next, got := profile.MarkUnavailable(block)
		if got != ErrBlock || !reflect.DeepEqual(next, profile) {
			t.Fatalf("MarkUnavailable(%d) = %#v, %v; want unchanged and ErrBlock", block, next, got)
		}
	}
	if err := profile.CheckRead(-1, -1); err != ErrBlock {
		t.Fatalf("block validation did not precede page: %v", err)
	}
}

func TestAllReachableMasksThroughFourBlocksMatchSetModel(t *testing.T) {
	transitions, observations := 0, 0
	for blocks := 1; blocks <= 4; blocks++ {
		for pages := 1; pages <= 4; pages++ {
			for mask := 0; mask < 1<<blocks; mask++ {
				profile, err := New(blocks, pages)
				if err != nil {
					t.Fatal(err)
				}
				model := make(map[int]bool)
				predecessors := []Profile{profile}
				predecessorModels := []map[int]bool{cloneSet(model)}
				for block := 0; block < blocks; block++ {
					if mask&(1<<block) == 0 {
						continue
					}
					profile, err = profile.MarkUnavailable(block)
					if err != nil {
						t.Fatal(err)
					}
					model[block] = true
					predecessors = append(predecessors, profile)
					predecessorModels = append(predecessorModels, cloneSet(model))
					// Repeating a mark must preserve the same observable mask.
					retried, retryErr := profile.MarkUnavailable(block)
					if retryErr != nil || !reflect.DeepEqual(retried.UnavailableBlocks(), modelBlocks(model)) {
						t.Fatalf("mask=%04b retry=%d => %v/%v", mask, block, retried.UnavailableBlocks(), retryErr)
					}
					for candidateBlock := -1; candidateBlock <= blocks; candidateBlock++ {
						for page := -1; page <= pages; page++ {
							if got, want := retried.CheckRead(candidateBlock, page), modelReadError(blocks, pages, model, candidateBlock, page); got != want {
								t.Fatalf("retry mask=%04b address=%d/%d got=%v want=%v", mask, candidateBlock, page, got, want)
							}
							observations++
						}
					}
					transitions++
				}
				for index, prior := range predecessors {
					want := modelBlocks(predecessorModels[index])
					if got := prior.UnavailableBlocks(); !reflect.DeepEqual(got, want) {
						t.Fatalf("mask=%04b prior=%d got=%v want=%v", mask, index, got, want)
					}
					for block := -1; block <= blocks; block++ {
						for page := -1; page <= pages; page++ {
							if got, expected := prior.CheckRead(block, page), modelReadError(blocks, pages, predecessorModels[index], block, page); got != expected {
								t.Fatalf("mask=%04b prior=%d address=%d/%d got=%v want=%v", mask, index, block, page, got, expected)
							}
							observations++
						}
					}
				}
			}
		}
	}
	t.Logf("reachable-mask transitions=%d; address observations=%d", transitions, observations)
}

func TestSeededHistoriesMatchIndependentSetModel(t *testing.T) {
	const seed = 0x53455256
	rng := rand.New(rand.NewSource(seed))
	for history := 0; history < 5_000; history++ {
		blocks, pages := 1+rng.Intn(32), 1+rng.Intn(16)
		profile, err := New(blocks, pages)
		if err != nil {
			t.Fatal(err)
		}
		model := make(map[int]bool)
		predecessors := []Profile{profile}
		models := []map[int]bool{cloneSet(model)}
		for step := 0; step < 40; step++ {
			block := rng.Intn(blocks+2) - 1
			if rng.Intn(2) == 0 {
				next, gotErr := profile.MarkUnavailable(block)
				wantErr := error(nil)
				if block < 0 || block >= blocks {
					wantErr = ErrBlock
				} else {
					model[block] = true
				}
				if gotErr != wantErr {
					t.Fatalf("seed=%d history=%d step=%d mark(%d) err=%v want=%v", seed, history, step, block, gotErr, wantErr)
				}
				profile = next
				predecessors = append(predecessors, profile)
				models = append(models, cloneSet(model))
			} else {
				page := rng.Intn(pages+2) - 1
				want := modelReadError(blocks, pages, model, block, page)
				if got := profile.CheckRead(block, page); got != want {
					t.Fatalf("seed=%d history=%d step=%d read(%d,%d)=%v want=%v", seed, history, step, block, page, got, want)
				}
			}
			for index, prior := range predecessors {
				if got, want := prior.UnavailableBlocks(), modelBlocks(models[index]); !reflect.DeepEqual(got, want) {
					t.Fatalf("seed=%d history=%d step=%d predecessor=%d got=%v want=%v", seed, history, step, index, got, want)
				}
			}
		}
	}
}

func FuzzProfileHistories(f *testing.F) {
	f.Add([]byte{2, 3, 0, 0, 0, 0, 1, 0, 1, 1, 255, 3})
	f.Add([]byte{1, 1, 0, 1, 0, 0, 0, 255})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 4_096 {
			t.Skip()
		}
		blocks, pages := 1, 1
		if len(data) > 0 {
			blocks += int(data[0] % 32)
		}
		if len(data) > 1 {
			pages += int(data[1] % 16)
		}
		profile, err := New(blocks, pages)
		if err != nil {
			t.Fatal(err)
		}
		model := make(map[int]bool)
		for offset := 2; offset+2 < len(data); offset += 3 {
			block := int(int8(data[offset]))
			page := int(int8(data[offset+1]))
			switch data[offset+2] & 1 {
			case 0:
				next, gotErr := profile.MarkUnavailable(block)
				wantErr := error(nil)
				if block < 0 || block >= blocks {
					wantErr = ErrBlock
				} else {
					model[block] = true
				}
				if gotErr != wantErr {
					t.Fatalf("mark(%d) error=%v want=%v", block, gotErr, wantErr)
				}
				profile = next
			case 1:
				if got, want := profile.CheckRead(block, page), modelReadError(blocks, pages, model, block, page); got != want {
					t.Fatalf("read(%d,%d)=%v want=%v", block, page, got, want)
				}
			}
			if got, want := profile.UnavailableBlocks(), modelBlocks(model); !reflect.DeepEqual(got, want) {
				t.Fatalf("blocks=%v want=%v", got, want)
			}
		}
	})
}

func modelReadError(blocks, pages int, unavailable map[int]bool, block, page int) error {
	if block < 0 || block >= blocks {
		return ErrBlock
	}
	if page < 0 || page >= pages {
		return ErrPage
	}
	if unavailable[block] {
		return ErrBlockUnavailable
	}
	return nil
}

func modelBlocks(unavailable map[int]bool) []int {
	blocks := make([]int, 0, len(unavailable))
	for block := range unavailable {
		blocks = append(blocks, block)
	}
	for index := 1; index < len(blocks); index++ {
		for previous := index; previous > 0 && blocks[previous] < blocks[previous-1]; previous-- {
			blocks[previous], blocks[previous-1] = blocks[previous-1], blocks[previous]
		}
	}
	return blocks
}

func cloneSet(source map[int]bool) map[int]bool {
	copySet := make(map[int]bool, len(source))
	for block, unavailable := range source {
		copySet[block] = unavailable
	}
	return copySet
}
