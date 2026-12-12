package storagesstblockextent

import (
	"errors"
	"math"
	"math/big"
	"testing"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
)

func TestResolveBoundaries(t *testing.T) {
	cases := []struct {
		name   string
		handle storagesstblockhandle.Handle
		region int64
		want   Extent
	}{
		{"first empty payload", storagesstblockhandle.Handle{}, 5, Extent{0, 5, 5}},
		{"exact end", storagesstblockhandle.Handle{Offset: 7, Size: 9}, 21, Extent{7, 14, 21}},
		{"zero region and empty payload", storagesstblockhandle.Handle{}, 5, Extent{0, 5, 5}},
		{"maximum signed end", storagesstblockhandle.Handle{Offset: math.MaxInt64 - 5, Size: 0}, math.MaxInt64, Extent{math.MaxInt64 - 5, 5, math.MaxInt64}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Resolve(tc.handle, tc.region)
			if err != nil || got != tc.want {
				t.Fatalf("Resolve(%+v, %d) = %+v, %v; want %+v", tc.handle, tc.region, got, err, tc.want)
			}
		})
	}
}

func TestResolveRefusalOrderAndZeroResult(t *testing.T) {
	cases := []struct {
		name   string
		handle storagesstblockhandle.Handle
		region int64
		want   error
	}{
		{"negative end precedes handle", storagesstblockhandle.Handle{Offset: storagesstblockhandle.Unset, Size: storagesstblockhandle.Unset}, -1, ErrInvalidRegionEnd},
		{"unset offset", storagesstblockhandle.Handle{Offset: storagesstblockhandle.Unset}, 0, storagesstblockhandle.ErrUnsetField},
		{"unset size", storagesstblockhandle.Handle{Size: storagesstblockhandle.Unset}, 5, storagesstblockhandle.ErrUnsetField},
		{"size limit before outside offset", storagesstblockhandle.Handle{Offset: 10, Size: storagesstblocktrailer.MaxPayloadBytes + 1}, 1, storagesstblocktrailer.ErrPayloadTooLarge},
		{"offset beyond region", storagesstblockhandle.Handle{Offset: 6}, 5, ErrOutsideRegion},
		{"trailer crosses region", storagesstblockhandle.Handle{Offset: 1, Size: 0}, 5, ErrOutsideRegion},
		{"large unsigned offset", storagesstblockhandle.Handle{Offset: math.MaxUint64 - 1}, math.MaxInt64, ErrOutsideRegion},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Resolve(tc.handle, tc.region)
			if !errors.Is(err, tc.want) {
				t.Fatalf("error = %v; want errors.Is(_, %v)", err, tc.want)
			}
			if got != (Extent{}) {
				t.Fatalf("refusal returned partial extent: %+v", got)
			}
		})
	}
}

func TestResolveAgainstWideIntegerOracle(t *testing.T) {
	region := big.NewInt(math.MaxInt64)
	for _, offset := range []uint64{0, 1, 5, 1 << 32, math.MaxInt64 - 5, math.MaxInt64, uint64(math.MaxInt64) + 1, math.MaxUint64 - 1} {
		for _, payload := range []uint64{0, 1, 5, storagesstblocktrailer.MaxPayloadBytes, storagesstblocktrailer.MaxPayloadBytes + 1} {
			handle := storagesstblockhandle.Handle{Offset: offset, Size: payload}
			got, err := Resolve(handle, math.MaxInt64)
			if payload > storagesstblocktrailer.MaxPayloadBytes {
				if !errors.Is(err, storagesstblocktrailer.ErrPayloadTooLarge) || got != (Extent{}) {
					t.Fatalf("oversize (%d,%d) = %+v, %v", offset, payload, got, err)
				}
				continue
			}
			length, _ := storagesstblocktrailer.FramedSize(payload)
			wideEnd := new(big.Int).Add(new(big.Int).SetUint64(offset), new(big.Int).SetUint64(length))
			fits := wideEnd.Cmp(region) <= 0
			if fits {
				want := Extent{Offset: int64(offset), Length: int64(length), End: wideEnd.Int64()}
				if err != nil || got != want {
					t.Fatalf("wide fit (%d,%d) = %+v, %v; want %+v", offset, payload, got, err, want)
				}
			} else if !errors.Is(err, ErrOutsideRegion) || got != (Extent{}) {
				t.Fatalf("wide outside (%d,%d) = %+v, %v", offset, payload, got, err)
			}
		}
	}
}

func TestResolveSuccessAllocatesNothing(t *testing.T) {
	handle := storagesstblockhandle.Handle{Offset: 1_000, Size: 4_096}
	allocations := testing.AllocsPerRun(1_000, func() {
		got, err := Resolve(handle, 10_000)
		if err != nil || got != (Extent{Offset: 1_000, Length: 4_101, End: 5_101}) {
			panic("unexpected extent")
		}
	})
	if allocations != 0 {
		t.Fatalf("successful resolution allocated %v objects", allocations)
	}
}

func FuzzResolveNeverReturnsInvalidRange(f *testing.F) {
	for _, seed := range []struct {
		offset uint64
		size   uint64
		region int64
	}{
		{0, 0, 5}, {1, 0, 5}, {math.MaxInt64, 0, math.MaxInt64},
		{math.MaxUint64 - 1, 0, math.MaxInt64}, {0, storagesstblocktrailer.MaxPayloadBytes + 1, math.MaxInt64},
	} {
		f.Add(seed.offset, seed.size, seed.region)
	}
	f.Fuzz(func(t *testing.T, offset, size uint64, region int64) {
		got, err := Resolve(storagesstblockhandle.Handle{Offset: offset, Size: size}, region)
		if err != nil {
			if got != (Extent{}) {
				t.Fatalf("error returned nonzero result: %+v, %v", got, err)
			}
			return
		}
		if region < 0 || got.Offset < 0 || got.Length < 5 || got.End < got.Offset || got.End > region || got.End-got.Offset != got.Length {
			t.Fatalf("invalid accepted extent: %+v for region %d", got, region)
		}
	})
}
