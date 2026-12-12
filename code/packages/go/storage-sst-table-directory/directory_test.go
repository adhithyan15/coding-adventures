package storagessttabledirectory

import (
	"errors"
	"math"
	"math/big"
	"testing"

	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
)

func TestResolveAdjacentAndGappedLayouts(t *testing.T) {
	cases := []struct {
		name   string
		footer storagessttablefooter.Footer
		want   Directory
	}{
		{
			name:   "adjacent",
			footer: storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 0, Size: 3}, Index: storagesstblockhandle.Handle{Offset: 8, Size: 4}},
			want:   Directory{FooterOffset: 52, Metaindex: storagesstblockextent.Extent{Offset: 0, Length: 8, End: 8}, Index: storagesstblockextent.Extent{Offset: 8, Length: 9, End: 17}},
		},
		{
			name:   "gapped",
			footer: storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 2, Size: 3}, Index: storagesstblockhandle.Handle{Offset: 13, Size: 4}},
			want:   Directory{FooterOffset: 52, Metaindex: storagesstblockextent.Extent{Offset: 2, Length: 8, End: 10}, Index: storagesstblockextent.Extent{Offset: 13, Length: 9, End: 22}},
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Resolve(tc.footer, 100)
			if err != nil || got != tc.want {
				t.Fatalf("Resolve() = %+v, %v; want %+v", got, err, tc.want)
			}
		})
	}
}

func TestResolveRefusalOrderAndZeroDirectory(t *testing.T) {
	valid := storagessttablefooter.Footer{
		Metaindex: storagesstblockhandle.Handle{Offset: 0, Size: 2},
		Index:     storagesstblockhandle.Handle{Offset: 7, Size: 2},
	}
	cases := []struct {
		name   string
		footer storagessttablefooter.Footer
		size   int64
		want   error
	}{
		{"negative file size", valid, -1, ErrTableTooShort},
		{"truncated footer", valid, 47, ErrTableTooShort},
		{"footer only", storagessttablefooter.Footer{}, 48, storagesstblockextent.ErrOutsideRegion},
		{"meta trailer truncated", storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 48, Size: 0}, Index: storagesstblockhandle.Handle{Offset: 0, Size: 0}}, 100, storagesstblockextent.ErrOutsideRegion},
		{"index trailer truncated", storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 0, Size: 1}, Index: storagesstblockhandle.Handle{Offset: 48, Size: 0}}, 100, storagesstblockextent.ErrOutsideRegion},
		{"meta after index", storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 10, Size: 0}, Index: storagesstblockhandle.Handle{Offset: 0, Size: 0}}, 100, ErrDirectoryOrder},
		{"overlap", storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 0, Size: 6}, Index: storagesstblockhandle.Handle{Offset: 10, Size: 0}}, 100, ErrDirectoryOrder},
		{"unset meta offset", storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: storagesstblockhandle.Unset}, Index: valid.Index}, 100, storagesstblockhandle.ErrUnsetField},
		{"oversized index payload", storagessttablefooter.Footer{Metaindex: valid.Metaindex, Index: storagesstblockhandle.Handle{Offset: 20, Size: storagesstblocktrailer.MaxPayloadBytes + 1}}, 2_000_000, storagesstblocktrailer.ErrPayloadTooLarge},
		{"unrepresentable index offset", storagessttablefooter.Footer{Metaindex: valid.Metaindex, Index: storagesstblockhandle.Handle{Offset: math.MaxUint64 - 1}}, math.MaxInt64, storagesstblockextent.ErrOutsideRegion},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Resolve(tc.footer, tc.size)
			if !errors.Is(err, tc.want) {
				t.Fatalf("error = %v, want errors.Is(_, %v)", err, tc.want)
			}
			if got != (Directory{}) {
				t.Fatalf("refusal returned partial directory %+v", got)
			}
		})
	}
}

func TestResolveMaxInt64FileSize(t *testing.T) {
	fileSize := int64(math.MaxInt64)
	footerOffset := fileSize - storagessttablefooter.FooterSize
	meta := storagesstblockhandle.Handle{Offset: uint64(footerOffset - 10), Size: 0}
	index := storagesstblockhandle.Handle{Offset: uint64(footerOffset - 5), Size: 0}
	got, err := Resolve(storagessttablefooter.Footer{Metaindex: meta, Index: index}, fileSize)
	want := Directory{
		FooterOffset: footerOffset,
		Metaindex:    storagesstblockextent.Extent{Offset: footerOffset - 10, Length: 5, End: footerOffset - 5},
		Index:        storagesstblockextent.Extent{Offset: footerOffset - 5, Length: 5, End: footerOffset},
	}
	if err != nil || got != want {
		t.Fatalf("MaxInt64 resolution = %+v, %v; want %+v", got, err, want)
	}
}

func TestResolveSuccessAllocatesNothing(t *testing.T) {
	footer := storagessttablefooter.Footer{
		Metaindex: storagesstblockhandle.Handle{Offset: 0, Size: 3},
		Index:     storagesstblockhandle.Handle{Offset: 8, Size: 4},
	}
	want := Directory{
		FooterOffset: 52,
		Metaindex:    storagesstblockextent.Extent{Offset: 0, Length: 8, End: 8},
		Index:        storagesstblockextent.Extent{Offset: 8, Length: 9, End: 17},
	}
	allocations := testing.AllocsPerRun(1_000, func() {
		got, err := Resolve(footer, 100)
		if err != nil || got != want {
			panic("unexpected directory")
		}
	})
	if allocations != 0 {
		t.Fatalf("successful directory resolution allocated %v objects", allocations)
	}
}

func TestResolveAgainstIndependentSmallIntervalOracle(t *testing.T) {
	for fileSize := int64(48); fileSize <= 60; fileSize++ {
		for metaOffset := uint64(0); metaOffset <= 14; metaOffset++ {
			for metaSize := uint64(0); metaSize <= 5; metaSize++ {
				for indexOffset := uint64(0); indexOffset <= 14; indexOffset++ {
					for indexSize := uint64(0); indexSize <= 5; indexSize++ {
						footer := storagessttablefooter.Footer{
							Metaindex: storagesstblockhandle.Handle{Offset: metaOffset, Size: metaSize},
							Index:     storagesstblockhandle.Handle{Offset: indexOffset, Size: indexSize},
						}
						got, err := Resolve(footer, fileSize)
						want, wantErr := intervalOracle(footer, fileSize)
						if !errors.Is(err, wantErr) || got != want {
							t.Fatalf("file=%d meta=(%d,%d) index=(%d,%d): got %+v %v; want %+v %v", fileSize, metaOffset, metaSize, indexOffset, indexSize, got, err, want, wantErr)
						}
					}
				}
			}
		}
	}
}

func intervalOracle(footer storagessttablefooter.Footer, fileSize int64) (Directory, error) {
	if fileSize < storagessttablefooter.FooterSize {
		return Directory{}, ErrTableTooShort
	}
	footerEnd := big.NewInt(fileSize - storagessttablefooter.FooterSize)
	resolve := func(handle storagesstblockhandle.Handle) (storagesstblockextent.Extent, error) {
		if handle.Offset == storagesstblockhandle.Unset || handle.Size == storagesstblockhandle.Unset {
			return storagesstblockextent.Extent{}, storagesstblockhandle.ErrUnsetField
		}
		if handle.Size > storagesstblocktrailer.MaxPayloadBytes {
			return storagesstblockextent.Extent{}, storagesstblocktrailer.ErrPayloadTooLarge
		}
		start := new(big.Int).SetUint64(handle.Offset)
		length := new(big.Int).Add(new(big.Int).SetUint64(handle.Size), big.NewInt(5))
		end := new(big.Int).Add(new(big.Int).Set(start), length)
		if end.Cmp(footerEnd) > 0 {
			return storagesstblockextent.Extent{}, storagesstblockextent.ErrOutsideRegion
		}
		return storagesstblockextent.Extent{Offset: start.Int64(), Length: length.Int64(), End: end.Int64()}, nil
	}
	meta, err := resolve(footer.Metaindex)
	if err != nil {
		return Directory{}, err
	}
	index, err := resolve(footer.Index)
	if err != nil {
		return Directory{}, err
	}
	if meta.End > index.Offset {
		return Directory{}, ErrDirectoryOrder
	}
	return Directory{FooterOffset: footerEnd.Int64(), Metaindex: meta, Index: index}, nil
}

func FuzzResolveNeverReturnsPartialDirectory(f *testing.F) {
	f.Add(uint64(0), uint64(0), uint64(5), uint64(0), int64(58))
	f.Add(uint64(math.MaxUint64-1), uint64(0), uint64(0), uint64(0), int64(math.MaxInt64))
	f.Fuzz(func(t *testing.T, metaOffset, metaSize, indexOffset, indexSize uint64, fileSize int64) {
		footer := storagessttablefooter.Footer{
			Metaindex: storagesstblockhandle.Handle{Offset: metaOffset, Size: metaSize},
			Index:     storagesstblockhandle.Handle{Offset: indexOffset, Size: indexSize},
		}
		got, err := Resolve(footer, fileSize)
		if err != nil {
			if got != (Directory{}) {
				t.Fatalf("error returned partial directory %+v", got)
			}
			return
		}
		if got.FooterOffset < 0 || got.FooterOffset > fileSize || got.Metaindex.End > got.Index.Offset || got.Index.End > got.FooterOffset {
			t.Fatalf("invalid directory %+v for file size %d", got, fileSize)
		}
	})
}
