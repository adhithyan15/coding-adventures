package storagepageownershipplacement

import (
	"math"
	"math/big"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

const modelMaxBlocks int64 = 9_007_199_254_740_991
const modelMaxPageBytes int64 = 65_536

func modelValidateLayout(layout storagepagelayout.Layout) error {
	g := layout.Geometry
	if g.BlockCount < 1 || g.BlockCount > modelMaxBlocks || g.BytesPerBlock < 1 || g.BytesPerBlock > modelMaxPageBytes {
		return blockdevicecontract.ErrInvalidGeometry
	}
	first := big.NewInt(layout.FirstBlock)
	count := big.NewInt(layout.PageCount)
	perPage := big.NewInt(layout.BlocksPerPage)
	blocks := big.NewInt(g.BlockCount)
	if layout.FirstBlock < 0 || layout.FirstBlock >= g.BlockCount || layout.PageCount < 1 || layout.BlocksPerPage < 1 {
		return storagepagelayout.ErrInvalidLayout
	}
	maxPerPage := modelMaxPageBytes / g.BytesPerBlock
	if layout.BlocksPerPage > maxPerPage {
		return storagepagelayout.ErrInvalidLayout
	}
	remaining := new(big.Int).Sub(blocks, first)
	if new(big.Int).Mul(count, perPage).Cmp(remaining) > 0 {
		return storagepagelayout.ErrInvalidLayout
	}
	return nil
}

func modelCellID(data storagepagelayout.Layout, managed, cells PageRange, pageID int64) (int64, error) {
	if err := modelValidateLayout(data); err != nil {
		return 0, err
	}
	valid := func(r PageRange) bool {
		if r.First < 0 || r.Count <= 0 || r.First >= data.PageCount {
			return false
		}
		end := new(big.Int).Add(big.NewInt(r.First), big.NewInt(r.Count))
		return end.Cmp(big.NewInt(data.PageCount)) <= 0
	}
	if !valid(managed) {
		return 0, ErrManagedRange
	}
	if !valid(cells) {
		return 0, ErrCellRange
	}
	if managed.Count != cells.Count {
		return 0, ErrCount
	}
	managedEnd := new(big.Int).Add(big.NewInt(managed.First), big.NewInt(managed.Count))
	cellsEnd := new(big.Int).Add(big.NewInt(cells.First), big.NewInt(cells.Count))
	if big.NewInt(managed.First).Cmp(cellsEnd) < 0 && big.NewInt(cells.First).Cmp(managedEnd) < 0 {
		return 0, ErrOverlap
	}
	if pageID < managed.First || pageID >= managedEnd.Int64() {
		return 0, ErrManagedPage
	}
	ordinal := new(big.Int).Sub(big.NewInt(pageID), big.NewInt(managed.First))
	return new(big.Int).Add(big.NewInt(cells.First), ordinal).Int64(), nil
}

func smallLayout(pageCount int64) storagepagelayout.Layout {
	return storagepagelayout.Layout{
		Geometry:      blockdevicecontract.Geometry{BlockCount: 128, BytesPerBlock: 8},
		FirstBlock:    11,
		PageCount:     pageCount,
		BlocksPerPage: 2,
	}
}

func TestFiniteRangesAgainstIndependentSetModel(t *testing.T) {
	for pageCount := int64(1); pageCount <= 10; pageCount++ {
		data := smallLayout(pageCount)
		for managedFirst := int64(0); managedFirst <= pageCount; managedFirst++ {
			for managedCount := int64(-1); managedCount <= pageCount+1; managedCount++ {
				managed := PageRange{First: managedFirst, Count: managedCount}
				for cellFirst := int64(0); cellFirst <= pageCount; cellFirst++ {
					for cellCount := int64(-1); cellCount <= pageCount+1; cellCount++ {
						cells := PageRange{First: cellFirst, Count: cellCount}
						for pageID := int64(-1); pageID <= pageCount; pageID++ {
							got, gotErr := CellID(data, managed, cells, pageID)
							want, wantErr := modelCellID(data, managed, cells, pageID)
							if gotErr != wantErr || got != want {
								t.Fatalf("layout=%+v managed=%+v cells=%+v page=%d: got=(%d,%v), want=(%d,%v)", data, managed, cells, pageID, got, gotErr, want, wantErr)
							}
							if gotErr != nil && got != 0 {
								t.Fatalf("refusal returned nonzero ID: %d", got)
							}
						}
					}
				}
			}
		}
	}
}

func TestPrecedenceTouchingAndRelativeOrdinal(t *testing.T) {
	data := smallLayout(20)
	managed := PageRange{First: 5, Count: 4}
	cells := PageRange{First: 9, Count: 4}
	for ordinal := int64(0); ordinal < managed.Count; ordinal++ {
		got, err := CellID(data, managed, cells, managed.First+ordinal)
		if err != nil || got != cells.First+ordinal {
			t.Fatalf("ordinal %d => (%d,%v)", ordinal, got, err)
		}
	}
	// Reversed placement remains valid; the ranges only touch at an exclusive end.
	got, err := CellID(data, cells, managed, 9)
	if err != nil || got != 5 {
		t.Fatalf("reverse/touch placement=(%d,%v)", got, err)
	}
	badGeometry := data
	badGeometry.Geometry.BlockCount = 0
	if got, err := CellID(badGeometry, PageRange{}, PageRange{}, math.MaxInt64); got != 0 || err != blockdevicecontract.ErrInvalidGeometry {
		t.Fatalf("layout precedence=(%d,%v)", got, err)
	}
	if got, err := CellID(data, PageRange{First: -1, Count: 1}, PageRange{First: 0, Count: 1}, 0); got != 0 || err != ErrManagedRange {
		t.Fatalf("managed range precedence=(%d,%v)", got, err)
	}
	if got, err := CellID(data, PageRange{First: 0, Count: 1}, PageRange{First: -1, Count: 1}, 0); got != 0 || err != ErrCellRange {
		t.Fatalf("cell range=(%d,%v)", got, err)
	}
	if got, err := CellID(data, PageRange{First: 0, Count: 2}, PageRange{First: 3, Count: 1}, 0); got != 0 || err != ErrCount {
		t.Fatalf("count precedence=(%d,%v)", got, err)
	}
	if got, err := CellID(data, PageRange{First: 2, Count: 4}, PageRange{First: 5, Count: 4}, 2); got != 0 || err != ErrOverlap {
		t.Fatalf("overlap precedence=(%d,%v)", got, err)
	}
	if got, err := CellID(data, managed, cells, 4); got != 0 || err != ErrManagedPage {
		t.Fatalf("candidate=(%d,%v)", got, err)
	}
}

func TestOverlapRefused(t *testing.T) {
	data := smallLayout(16)
	if got, err := CellID(data, PageRange{First: 2, Count: 5}, PageRange{First: 6, Count: 5}, 2); got != 0 || err != ErrOverlap {
		t.Fatalf("overlapping ranges=(%d,%v), want zero and ErrOverlap", got, err)
	}
}

func TestCellOrdinalMatchesManagedOffset(t *testing.T) {
	data := smallLayout(16)
	managed := PageRange{First: 3, Count: 3}
	cells := PageRange{First: 10, Count: 3}
	for ordinal := int64(0); ordinal < managed.Count; ordinal++ {
		got, err := CellID(data, managed, cells, managed.First+ordinal)
		if err != nil || got != cells.First+ordinal {
			t.Fatalf("ordinal %d mapped to (%d,%v), want %d", ordinal, got, err, cells.First+ordinal)
		}
	}
}

func TestInvalidDataLayoutPrecedesEveryRangeAndCandidate(t *testing.T) {
	cases := []struct {
		layout storagepagelayout.Layout
		want   error
	}{
		{storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: math.MaxInt64, BytesPerBlock: 1}, FirstBlock: -1, PageCount: 1, BlocksPerPage: 1}, blockdevicecontract.ErrInvalidGeometry},
		{storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: 10, BytesPerBlock: 8}, FirstBlock: 9, PageCount: math.MaxInt64, BlocksPerPage: 1}, storagepagelayout.ErrInvalidLayout},
	}
	for _, test := range cases {
		if got, err := CellID(test.layout, PageRange{First: -1}, PageRange{First: -1}, math.MaxInt64); got != 0 || err != test.want {
			t.Fatalf("invalid layout=(%d,%v), want %v", got, err, test.want)
		}
	}
}

func TestPlacementUsesRelativePageIDsAcrossPhysicalOffsets(t *testing.T) {
	first := smallLayout(20)
	second := first
	second.FirstBlock = 49
	second.BlocksPerPage = 3
	second.Geometry.BlockCount = 256
	managed := PageRange{First: 4, Count: 3}
	cells := PageRange{First: 12, Count: 3}
	for pageID := managed.First; pageID < managed.First+managed.Count; pageID++ {
		firstID, firstErr := CellID(first, managed, cells, pageID)
		secondID, secondErr := CellID(second, managed, cells, pageID)
		if firstErr != nil || secondErr != nil || firstID != secondID {
			t.Fatalf("relative mapping changed with physical layout: (%d,%v) vs (%d,%v)", firstID, firstErr, secondID, secondErr)
		}
	}
}

func FuzzCellIDAgainstBigIntRangeModel(f *testing.F) {
	for _, values := range [][9]int64{
		{128, 8, 11, 20, 2, 4, 10, 4, 3},
		{128, 8, 11, 20, 5, 4, 9, 4, 8},
		{0, 0, -1, 0, -1, -1, math.MaxInt64, math.MinInt64, math.MinInt64},
		{math.MaxInt64, 1, 0, math.MaxInt64, 0, math.MaxInt64, 0, math.MaxInt64, 0},
	} {
		f.Add(values[0], values[1], values[2], values[3], values[4], values[5], values[6], values[7], values[8])
	}
	f.Fuzz(func(t *testing.T, blockCount, bytesPerBlock, firstBlock, pageCount, managedFirst, managedCount, cellFirst, cellCount, pageID int64) {
		layout := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{BlockCount: blockCount, BytesPerBlock: bytesPerBlock}, FirstBlock: firstBlock, PageCount: pageCount, BlocksPerPage: 1}
		managed := PageRange{First: managedFirst, Count: managedCount}
		cells := PageRange{First: cellFirst, Count: cellCount}
		got, gotErr := CellID(layout, managed, cells, pageID)
		want, wantErr := modelCellID(layout, managed, cells, pageID)
		if gotErr != wantErr || got != want {
			t.Fatalf("got=(%d,%v) want=(%d,%v) layout=%+v managed=%+v cells=%+v candidate=%d", got, gotErr, want, wantErr, layout, managed, cells, pageID)
		}
	})
}
