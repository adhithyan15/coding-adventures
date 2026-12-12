package ftlmetadatalayout

import (
	"errors"
	"math"
	"math/rand"
	"testing"
)

func requireError(t *testing.T, got, want error) {
	t.Helper()
	if !errors.Is(got, want) {
		t.Fatalf("error = %v, want %v", got, want)
	}
}

func TestValidationOrderAndSignedBoundaries(t *testing.T) {
	if _, err := New(1, 0, []int64{-1}); !errors.Is(err, ErrGeometry) {
		t.Fatalf("geometry must precede count and elements: %v", err)
	}
	if _, err := New(math.MaxInt64, 1, []int64{0}); !errors.Is(err, ErrGeometry) {
		t.Fatalf("overflowing geometry accepted: %v", err)
	}
	if _, err := New(17, 8, []int64{0}); !errors.Is(err, ErrGeometry) {
		t.Fatalf("129 pages accepted: %v", err)
	}
	if _, err := New(16, 8, []int64{0}); err != nil {
		t.Fatalf("exact 128-page boundary refused: %v", err)
	}
	for _, assignments := range [][]int64{nil, {}, {0, 1}} {
		if _, err := New(2, 1, assignments); !errors.Is(err, ErrMetadataCount) {
			t.Fatalf("assignments %v: got %v, want count error", assignments, err)
		}
	}
	for _, assignments := range [][]int64{{1, -1}, {-1}, {3}} {
		if _, err := New(3, 1, assignments); !errors.Is(err, ErrBlock) {
			t.Fatalf("assignments %v: got %v, want block error", assignments, err)
		}
	}
	for _, assignments := range [][]int64{{1, 1}, {2, 1}} {
		if _, err := New(3, 1, assignments); !errors.Is(err, ErrMetadataOrder) {
			t.Fatalf("assignments %v: got %v, want order error", assignments, err)
		}
	}

	var zero Layout
	if got, err := zero.Contains(0); got || !errors.Is(err, ErrUnconfigured) {
		t.Fatalf("zero Contains = (%v,%v)", got, err)
	}
	if width, mask, err := zero.BlockFence(); width != 0 || mask != nil || !errors.Is(err, ErrUnconfigured) {
		t.Fatalf("zero BlockFence = (%d,%v,%v)", width, mask, err)
	}
	if mask, err := zero.PageFence(); mask != nil || !errors.Is(err, ErrUnconfigured) {
		t.Fatalf("zero PageFence = (%v,%v)", mask, err)
	}
	layout, err := New(4, 2, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	for _, address := range []int64{-1, math.MinInt64, math.MaxInt64, 4} {
		if got, err := layout.Contains(address); got || !errors.Is(err, ErrBlock) {
			t.Fatalf("Contains(%d) = (%v,%v)", address, got, err)
		}
	}
}

func TestReservationsAreCopiedAndMasksDetached(t *testing.T) {
	assignments := []int64{0, 2, 4}
	layout, err := New(5, 3, assignments)
	if err != nil {
		t.Fatal(err)
	}
	assignments[0] = 1
	width, blocks, err := layout.BlockFence()
	if err != nil || width != 3 {
		t.Fatalf("BlockFence = (%d,%v,%v)", width, blocks, err)
	}
	if want := []bool{true, false, true, false, true}; !equalBools(blocks, want) {
		t.Fatalf("block mask = %v, want %v", blocks, want)
	}
	pages, err := layout.PageFence()
	if err != nil {
		t.Fatal(err)
	}
	if want := []bool{true, true, true, false, false, false, true, true, true, false, false, false, true, true, true}; !equalBools(pages, want) {
		t.Fatalf("page mask = %v, want %v", pages, want)
	}
	blocks[0], pages[0] = false, false
	_, blocksAgain, err := layout.BlockFence()
	if err != nil || !blocksAgain[0] {
		t.Fatalf("block mask aliased prior result: %v (%v)", blocksAgain, err)
	}
	pagesAgain, err := layout.PageFence()
	if err != nil || !pagesAgain[0] {
		t.Fatalf("page mask aliased prior result: %v (%v)", pagesAgain, err)
	}
}

func TestExhaustiveSmallReservationsAgainstIndependentModel(t *testing.T) {
	layouts := 0
	for blocks := int64(2); blocks <= 8; blocks++ {
		for bits := uint64(1); bits < (uint64(1)<<blocks)-1; bits++ {
			assignments := make([]int64, 0, blocks)
			for block := int64(0); block < blocks; block++ {
				if bits&(uint64(1)<<block) != 0 {
					assignments = append(assignments, block)
				}
			}
			width := int64(1 + layouts%maxInt(1, int(blocks)))
			if blocks*width > maxPhysicalPages {
				width = 1
			}
			layout, err := New(blocks, width, assignments)
			if err != nil {
				t.Fatal(err)
			}
			checkAgainstModel(t, layout, blocks, width, assignments)
			layouts++
		}
	}
	if layouts != 494 {
		t.Fatalf("exhaustive layouts = %d, want 494", layouts)
	}
}

func TestAllBoundedGeometryPairs(t *testing.T) {
	geometries := 0
	for blocks := int64(2); blocks <= 128; blocks++ {
		for width := int64(1); blocks*width <= maxPhysicalPages; width++ {
			layout, err := New(blocks, width, []int64{blocks - 1})
			if err != nil {
				t.Fatalf("geometry %dx%d: %v", blocks, width, err)
			}
			checkAgainstModel(t, layout, blocks, width, []int64{blocks - 1})
			geometries++
		}
	}
	if geometries != 517 {
		t.Fatalf("bounded geometries = %d, want 517", geometries)
	}
}

func TestSeededLayoutsAgainstModel(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B2A))
	for sample := 0; sample < 2048; sample++ {
		blocks := int64(2 + random.Intn(127))
		width := int64(1 + random.Intn(int(maxPhysicalPages/blocks)))
		permutation := random.Perm(int(blocks))
		count := 1 + random.Intn(int(blocks)-1)
		assignments := make([]int64, count)
		for index := range assignments {
			assignments[index] = int64(permutation[index])
		}
		// Metadata order is part of the input contract, not set semantics.
		for i := 1; i < len(assignments); i++ {
			for j := i; j > 0 && assignments[j] < assignments[j-1]; j-- {
				assignments[j], assignments[j-1] = assignments[j-1], assignments[j]
			}
		}
		layout, err := New(blocks, width, assignments)
		if err != nil {
			t.Fatalf("sample %d: %v", sample, err)
		}
		checkAgainstModel(t, layout, blocks, width, assignments)
	}
}

func FuzzLayoutMasks(f *testing.F) {
	f.Add([]byte{8, 4, 0, 3})
	f.Add([]byte{2, 1, 0})
	f.Add([]byte{0xff})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 256 {
			t.Skip()
		}
		blocks := int64(2)
		width := int64(1)
		if len(data) > 0 {
			blocks += int64(data[0] % 127)
		}
		if len(data) > 1 {
			width += int64(data[1] % byte(maxPhysicalPages/blocks))
		}
		chosen := make([]bool, int(blocks))
		for _, value := range data[minInt(2, len(data)):] {
			index := int64(value) % blocks
			chosen[index] = true
		}
		assignments := make([]int64, 0, blocks)
		for block, present := range chosen {
			if present {
				assignments = append(assignments, int64(block))
			}
		}
		if len(assignments) == 0 {
			assignments = append(assignments, 0)
		}
		if len(assignments) == int(blocks) {
			assignments = assignments[:len(assignments)-1]
		}
		layout, err := New(blocks, width, assignments)
		if err != nil {
			t.Fatalf("generated valid layout refused: %v", err)
		}
		checkAgainstModel(t, layout, blocks, width, assignments)
	})
}

func checkAgainstModel(t *testing.T, layout Layout, blocks, width int64, assignments []int64) {
	t.Helper()
	wantBlocks := make([]bool, int(blocks))
	wantPages := make([]bool, int(blocks*width))
	for _, block := range assignments {
		wantBlocks[int(block)] = true
		for page := block * width; page < (block+1)*width; page++ {
			wantPages[int(page)] = true
		}
	}
	gotWidth, gotBlocks, err := layout.BlockFence()
	if err != nil || gotWidth != width || !equalBools(gotBlocks, wantBlocks) {
		t.Fatalf("BlockFence=(%d,%v,%v), want (%d,%v)", gotWidth, gotBlocks, err, width, wantBlocks)
	}
	gotPages, err := layout.PageFence()
	if err != nil || !equalBools(gotPages, wantPages) {
		t.Fatalf("PageFence=(%v,%v), want %v", gotPages, err, wantPages)
	}
	for block := int64(0); block < blocks; block++ {
		got, err := layout.Contains(block)
		if err != nil || got != wantBlocks[int(block)] {
			t.Fatalf("Contains(%d)=(%v,%v), want %v", block, got, err, wantBlocks[int(block)])
		}
	}
}

func equalBools(left, right []bool) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func maxInt(left, right int) int {
	if left > right {
		return left
	}
	return right
}

func minInt(left, right int) int {
	if left < right {
		return left
	}
	return right
}
