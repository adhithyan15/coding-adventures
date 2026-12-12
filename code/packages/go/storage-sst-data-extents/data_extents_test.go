package storagesstdataextents

import (
	"encoding/binary"
	"errors"
	"math"
	"math/big"
	"testing"

	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
)

func TestResolveAdjacentAndGappedExtents(t *testing.T) {
	cases := []struct {
		name    string
		handles []storagesstblockhandle.Handle
		want    [][3]int64
	}{
		{"adjacent", []storagesstblockhandle.Handle{{Offset: 0, Size: 3}, {Offset: 8, Size: 4}, {Offset: 17, Size: 0}}, [][3]int64{{0, 8, 8}, {8, 9, 17}, {17, 5, 22}}},
		{"gapped", []storagesstblockhandle.Handle{{Offset: 2, Size: 3}, {Offset: 15, Size: 4}}, [][3]int64{{2, 8, 10}, {15, 9, 24}}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Resolve(tc.handles, 100)
			if err != nil || len(got) != len(tc.want) {
				t.Fatalf("Resolve() = %v, %v", got, err)
			}
			for i, extent := range got {
				if [3]int64{extent.Offset, extent.Length, extent.End} != tc.want[i] {
					t.Fatalf("extent %d = %+v; want %v", i, extent, tc.want[i])
				}
			}
		})
	}
}

func TestResolveRefusalsReturnNoPartialSlice(t *testing.T) {
	cases := []struct {
		name    string
		handles []storagesstblockhandle.Handle
		region  int64
		want    error
	}{
		{"negative region precedes oversized list", make([]storagesstblockhandle.Handle, MaxEntries+1), -1, storagesstblockextent.ErrInvalidRegionEnd},
		{"entry bound before handle work", append([]storagesstblockhandle.Handle{{Offset: storagesstblockhandle.Unset}}, make([]storagesstblockhandle.Handle, MaxEntries)...), 100, ErrTooManyEntries},
		{"first lower refusal", []storagesstblockhandle.Handle{{Offset: 0, Size: storagesstblocktrailer.MaxPayloadBytes + 1}}, 100, storagesstblocktrailer.ErrPayloadTooLarge},
		{"final lower refusal", []storagesstblockhandle.Handle{{Offset: 0, Size: 0}, {Offset: storagesstblockhandle.Unset, Size: 0}}, 100, storagesstblockhandle.ErrUnsetField},
		{"one trailer byte overlap", []storagesstblockhandle.Handle{{Offset: 0, Size: 4}, {Offset: 8, Size: 0}}, 100, ErrExtentOrder},
		{"duplicate offsets", []storagesstblockhandle.Handle{{Offset: 10, Size: 0}, {Offset: 10, Size: 0}}, 100, ErrExtentOrder},
		{"reversed", []storagesstblockhandle.Handle{{Offset: 10, Size: 0}, {Offset: 0, Size: 0}}, 100, ErrExtentOrder},
		{"last extent crosses bound", []storagesstblockhandle.Handle{{Offset: 0, Size: 0}, {Offset: 96, Size: 0}}, 100, storagesstblockextent.ErrOutsideRegion},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Resolve(tc.handles, tc.region)
			if !errors.Is(err, tc.want) {
				t.Fatalf("error = %v, want errors.Is(_, %v)", err, tc.want)
			}
			if got != nil {
				t.Fatalf("refusal returned partial extents: %+v", got)
			}
		})
	}
}

func TestResolveEmptyAndCapacity(t *testing.T) {
	if got, err := Resolve(nil, 0); err != nil || got != nil {
		t.Fatalf("empty result = %#v, %v", got, err)
	}
	handles := make([]storagesstblockhandle.Handle, MaxEntries)
	for i := range handles {
		handles[i] = storagesstblockhandle.Handle{Offset: uint64(i * 5), Size: 0}
	}
	got, err := Resolve(handles, MaxEntries*5)
	if err != nil || len(got) != MaxEntries {
		t.Fatalf("maximum list returned %d extents, %v", len(got), err)
	}
	if got[0].Offset != 0 || got[len(got)-1].End != MaxEntries*5 {
		t.Fatalf("capacity endpoints = %+v and %+v", got[0], got[len(got)-1])
	}
	if allocations := testing.AllocsPerRun(1_000, func() {
		value, err := Resolve(nil, 0)
		if err != nil || value != nil {
			panic("unexpected empty result")
		}
	}); allocations != 0 {
		t.Fatalf("empty successful resolution allocated %v objects", allocations)
	}
}

func TestResolveMaxInt64Boundary(t *testing.T) {
	region := int64(math.MaxInt64)
	handles := []storagesstblockhandle.Handle{
		{Offset: uint64(region - 10), Size: 0},
		{Offset: uint64(region - 5), Size: 0},
	}
	got, err := Resolve(handles, region)
	if err != nil || got[0].End != region-5 || got[1].End != region {
		t.Fatalf("MaxInt64 boundary = %+v, %v", got, err)
	}
}

func TestResolveAgainstIndependentWideOracle(t *testing.T) {
	for region := int64(0); region <= 48; region++ {
		for startA := uint64(0); startA <= 16; startA++ {
			for sizeA := uint64(0); sizeA <= 4; sizeA++ {
				for startB := uint64(0); startB <= 16; startB++ {
					for sizeB := uint64(0); sizeB <= 4; sizeB++ {
						handles := []storagesstblockhandle.Handle{{Offset: startA, Size: sizeA}, {Offset: startB, Size: sizeB}}
						got, err := Resolve(handles, region)
						want, wantErr := wideOracle(handles, region)
						if !errors.Is(err, wantErr) || !equalExtents(got, want) {
							t.Fatalf("region=%d handles=%v: got %v %v want %v %v", region, handles, got, err, want, wantErr)
						}
					}
				}
			}
		}
	}
	wide := []storagesstblockhandle.Handle{{Offset: math.MaxUint64 - 1, Size: 0}}
	if got, err := Resolve(wide, math.MaxInt64); !errors.Is(err, storagesstblockextent.ErrOutsideRegion) || got != nil {
		t.Fatalf("wide offset = %v, %v", got, err)
	}
}

func wideOracle(handles []storagesstblockhandle.Handle, region int64) ([]storagesstblockextent.Extent, error) {
	if region < 0 {
		return nil, storagesstblockextent.ErrInvalidRegionEnd
	}
	if len(handles) > MaxEntries {
		return nil, ErrTooManyEntries
	}
	var out []storagesstblockextent.Extent
	bound := big.NewInt(region)
	for i, handle := range handles {
		if handle.Offset == storagesstblockhandle.Unset || handle.Size == storagesstblockhandle.Unset {
			return nil, storagesstblockhandle.ErrUnsetField
		}
		if handle.Size > storagesstblocktrailer.MaxPayloadBytes {
			return nil, storagesstblocktrailer.ErrPayloadTooLarge
		}
		start := new(big.Int).SetUint64(handle.Offset)
		length := new(big.Int).Add(new(big.Int).SetUint64(handle.Size), big.NewInt(5))
		end := new(big.Int).Add(new(big.Int).Set(start), length)
		if start.Cmp(bound) > 0 || end.Cmp(bound) > 0 {
			return nil, storagesstblockextent.ErrOutsideRegion
		}
		extent := storagesstblockextent.Extent{Offset: start.Int64(), Length: length.Int64(), End: end.Int64()}
		if i > 0 && out[i-1].End > extent.Offset {
			return nil, ErrExtentOrder
		}
		out = append(out, extent)
	}
	return out, nil
}

func equalExtents(left, right []storagesstblockextent.Extent) bool {
	if len(left) != len(right) {
		return false
	}
	for i := range left {
		if left[i] != right[i] {
			return false
		}
	}
	return true
}

func FuzzResolveNeverReturnsPartialExtents(f *testing.F) {
	f.Add([]byte{0, 0, 5, 0}, int64(20))
	f.Add([]byte{0xff, 0xff, 0xff, 0xff}, int64(-1))
	f.Fuzz(func(t *testing.T, raw []byte, region int64) {
		if len(raw) > 256 {
			raw = raw[:256]
		}
		handles := make([]storagesstblockhandle.Handle, len(raw)/16)
		for i := range handles {
			handles[i] = storagesstblockhandle.Handle{
				Offset: binary.LittleEndian.Uint64(raw[i*16:]),
				Size:   binary.LittleEndian.Uint64(raw[i*16+8:]),
			}
		}
		got, err := Resolve(handles, region)
		if err != nil {
			if got != nil {
				t.Fatalf("error returned partial extents: %+v", got)
			}
			return
		}
		for i, extent := range got {
			if extent.Offset < 0 || extent.Length < 5 || extent.End > region || (i > 0 && got[i-1].End > extent.Offset) {
				t.Fatalf("invalid extent list: %+v", got)
			}
		}
	})
}
