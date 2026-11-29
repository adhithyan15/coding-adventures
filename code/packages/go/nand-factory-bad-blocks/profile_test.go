package nandfactorybadblocks

import (
	"errors"
	"math/rand"
	"testing"
)

func TestProfileConstructorPrecedenceAndBounds(t *testing.T) {
	if _, err := New(0, 0, make([]int, 2)); !errors.Is(err, ErrGeometry) {
		t.Fatalf("geometry must precede count: %v", err)
	}
	if _, err := New(1, 1, []int{-1, 0}); !errors.Is(err, ErrTooManyBadBlocks) {
		t.Fatalf("length must precede entries: %v", err)
	}
	if _, err := New(2, 2, []int{1, -1}); !errors.Is(err, ErrBlock) {
		t.Fatalf("address must precede order: %v", err)
	}
	for _, test := range []struct {
		name          string
		blocks, pages int
		bad           []int
		want          error
	}{
		{"invalid block", 2, 2, []int{2}, ErrBlock}, {"duplicate", 2, 2, []int{1, 1}, ErrBadBlockOrder}, {"decreasing", 3, 2, []int{2, 1}, ErrBadBlockOrder}, {"zero geometry", 0, 1, nil, ErrGeometry}, {"block cap", maxBlocks + 1, 1, nil, ErrGeometry}, {"page cap", 1, maxPagesPerBlock + 1, nil, ErrGeometry},
	} {
		t.Run(test.name, func(t *testing.T) {
			if _, err := New(test.blocks, test.pages, test.bad); !errors.Is(err, test.want) {
				t.Fatalf("New error=%v want %v", err, test.want)
			}
		})
	}
	accepted, err := New(maxBlocks, maxPagesPerBlock, make([]int, 0))
	if err != nil {
		t.Fatalf("maximum geometry refused: %v", err)
	}
	if err := accepted.CheckRead(maxBlocks-1, maxPagesPerBlock-1); err != nil {
		t.Fatalf("last maximum address refused: %v", err)
	}
	all := make([]int, maxBlocks)
	for index := range all {
		all[index] = index
	}
	if _, err := New(maxBlocks, 1, all); err != nil {
		t.Fatalf("maximum bad-block count refused: %v", err)
	}
}

func TestZeroValueAndDetachedBadBlockLists(t *testing.T) {
	var zero Profile
	if !errors.Is(zero.CheckRead(0, 0), ErrUnconfigured) {
		t.Fatalf("zero profile error=%v", zero.CheckRead(0, 0))
	}
	if got := zero.BadBlocks(); got == nil || len(got) != 0 {
		t.Fatalf("zero profile bad blocks=%v", got)
	}
	input := []int{1, 3}
	profile, err := New(4, 2, input)
	if err != nil {
		t.Fatal(err)
	}
	input[0] = 0
	got := profile.BadBlocks()
	if len(got) != 2 || got[0] != 1 || got[1] != 3 {
		t.Fatalf("constructor did not copy input: %v", got)
	}
	got[0] = 2
	if copied := profile.BadBlocks(); copied[0] != 1 {
		t.Fatalf("getter exposed owned list: %v", copied)
	}
	empty, err := New(1, 1, nil)
	if err != nil {
		t.Fatal(err)
	}
	if got := empty.BadBlocks(); got == nil || len(got) != 0 {
		t.Fatalf("empty list result=%v", got)
	}
}

func TestReadValidationBlockPrecedesPageAndFaultMembership(t *testing.T) {
	profile, err := New(2, 2, []int{1})
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		block, page int
		want        error
	}{{-1, 2, ErrBlock}, {2, -1, ErrBlock}, {0, -1, ErrPage}, {0, 2, ErrPage}, {1, 0, ErrFactoryBadBlock}, {1, 1, ErrFactoryBadBlock}, {0, 0, nil}} {
		if got := profile.CheckRead(test.block, test.page); !errors.Is(got, test.want) {
			t.Errorf("CheckRead(%d,%d)=%v want %v", test.block, test.page, got, test.want)
		}
	}
}

func TestLastConfiguredBlockIsAddressable(t *testing.T) {
	profile, err := New(2, 1, []int{0})
	if err != nil {
		t.Fatal(err)
	}
	if err := profile.CheckRead(1, 0); err != nil {
		t.Fatalf("last block was excluded: %v", err)
	}
}

func TestEverySmallMaskAndAddressMatchesMembershipModel(t *testing.T) {
	checked := 0
	for blocks := 1; blocks <= 5; blocks++ {
		for pages := 1; pages <= 3; pages++ {
			for mask := 0; mask < (1 << blocks); mask++ {
				bad := make([]int, 0, blocks)
				for block := 0; block < blocks; block++ {
					if mask&(1<<block) != 0 {
						bad = append(bad, block)
					}
				}
				profile, err := New(blocks, pages, bad)
				if err != nil {
					t.Fatal(err)
				}
				for block := -1; block <= blocks; block++ {
					for page := -1; page <= pages; page++ {
						want := oracleReadError(blocks, pages, bad, block, page)
						if got := profile.CheckRead(block, page); !sameProfileError(got, want) {
							t.Fatalf("geometry=%dx%d mask=%b address=%d/%d got=%v want=%v", blocks, pages, mask, block, page, got, want)
						}
						checked++
					}
				}
			}
		}
	}
	if checked < 4_000 {
		t.Fatalf("small exhaustive domain unexpectedly small: %d", checked)
	}
	t.Logf("bounded mask/address comparisons: %d", checked)
}

func TestSeededProfileHistoriesMatchMembershipModel(t *testing.T) {
	const seed = 0x42414442
	rng := rand.New(rand.NewSource(seed))
	for history := 0; history < 5_000; history++ {
		blocks := 1 + rng.Intn(32)
		pages := 1 + rng.Intn(16)
		bad := make([]int, 0, blocks)
		for block := 0; block < blocks; block++ {
			if rng.Intn(4) == 0 {
				bad = append(bad, block)
			}
		}
		profile, err := New(blocks, pages, bad)
		if err != nil {
			t.Fatal(err)
		}
		for step := 0; step < 32; step++ {
			block := rng.Intn(blocks+2) - 1
			page := rng.Intn(pages+2) - 1
			got := profile.CheckRead(block, page)
			want := oracleReadError(blocks, pages, bad, block, page)
			if !sameProfileError(got, want) {
				t.Fatalf("seed=%d history=%d step=%d address=%d/%d got=%v want=%v", seed, history, step, block, page, got, want)
			}
		}
	}
}

func oracleReadError(blocks, pages int, bad []int, block, page int) error {
	if block < 0 || block >= blocks {
		return ErrBlock
	}
	if page < 0 || page >= pages {
		return ErrPage
	}
	for _, candidate := range bad {
		if candidate == block {
			return ErrFactoryBadBlock
		}
	}
	return nil
}
func sameProfileError(got, want error) bool {
	if got == nil || want == nil {
		return got == nil && want == nil
	}
	return errors.Is(got, want) && errors.Is(want, got)
}
