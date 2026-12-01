package ftlmetadatacheckpointlayout

import (
	"errors"
	"math"
	"reflect"
	"testing"

	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
)

func TestNewAdmitsExactDetachedPartition(t *testing.T) {
	metadata, err := ftlmetadatalayout.New(6, 2, []int64{1, 3, 4})
	if err != nil {
		t.Fatal(err)
	}
	a, b := []int64{1}, []int64{3, 4}
	layout, err := New(metadata, a, b)
	if err != nil {
		t.Fatal(err)
	}
	a[0], b[0] = 5, 5
	got, err := layout.Reserve(BankA, 16, 0)
	if err != nil {
		t.Fatal(err)
	}
	want := Reservation{Fragments: []Slot{{Block: 1, Page: 0}}, Authority: Slot{Block: 1, Page: 1}, Suffix: []Slot{}}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("reserve = %#v, want %#v", got, want)
	}
}

func TestNewValidationAndOverlapBeforeMissing(t *testing.T) {
	valid, err := ftlmetadatalayout.New(6, 2, []int64{1, 3, 4})
	if err != nil {
		t.Fatal(err)
	}
	unconfigured := ftlmetadatalayout.Layout{}
	if _, err := New(unconfigured, []int64{1}, []int64{2}); !errors.Is(err, ftlmetadatalayout.ErrUnconfigured) {
		t.Fatalf("lower error = %v", err)
	}
	cases := []struct {
		name string
		a, b []int64
		want error
	}{
		{"empty", nil, []int64{1, 3, 4}, ErrEmptyBank},
		{"out of range", []int64{1, 6}, []int64{3, 4}, ErrBlock},
		{"not reserved", []int64{1, 2}, []int64{3, 4}, ErrUnreservedBlock},
		{"unordered", []int64{3, 1}, []int64{4}, ErrBlockOrder},
		{"overlap before missing", []int64{1, 3}, []int64{3, 4}, ErrRepeatedBlock},
		{"missing assignment", []int64{1}, []int64{3}, ErrMissingAssignment},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			layout, err := New(valid, tc.a, tc.b)
			if !errors.Is(err, tc.want) || !reflect.DeepEqual(layout, Layout{}) {
				t.Fatalf("New = %#v, %v; want zero, %v", layout, err, tc.want)
			}
		})
	}
}

func TestOverlappingBanksAreRejectedBeforeMissingAssignments(t *testing.T) {
	metadata, _ := ftlmetadatalayout.New(6, 2, []int64{1, 3, 4})
	layout, err := New(metadata, []int64{1, 3}, []int64{3, 4})
	if !errors.Is(err, ErrRepeatedBlock) || !reflect.DeepEqual(layout, Layout{}) {
		t.Fatalf("overlapping banks = %#v, %v", layout, err)
	}
}

func TestAuthorityConsumesOneReservedSlot(t *testing.T) {
	metadata, _ := ftlmetadatalayout.New(3, 1, []int64{1, 2})
	layout, err := New(metadata, []int64{1}, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	if reservation, err := layout.Reserve(BankA, 16, 0); !errors.Is(err, ErrInsufficientSpace) || !reflect.DeepEqual(reservation, Reservation{}) {
		t.Fatalf("single page cannot hold fragment and authority: %#v %v", reservation, err)
	}
}

func TestReserveErrorPrecedenceAndZero(t *testing.T) {
	var empty Layout
	if got, err := empty.Reserve(Bank(9), 0, -1); !errors.Is(err, ErrUnconfigured) || !reflect.DeepEqual(got, Reservation{}) {
		t.Fatalf("zero layout = %#v, %v", got, err)
	}
	metadata, _ := ftlmetadatalayout.New(4, 1, []int64{1, 2})
	layout, _ := New(metadata, []int64{1}, []int64{2})
	for _, tc := range []struct {
		name         string
		bank         Bank
		size, suffix int64
		want         error
	}{
		{"bank before size", Bank(9), 0, -1, ErrInvalidBank},
		{"size before suffix", BankA, 0, -1, ErrFrameSize},
		{"negative suffix", BankA, 16, -1, ErrSuffixCount},
		{"authority slot capacity", BankA, 16, 0, ErrInsufficientSpace},
		{"signed suffix capacity", BankB, 16, math.MaxInt64, ErrInsufficientSpace},
		{"too large frame", BankB, ftlmetadatacheckpointrecord.MaxFrameSize + 1, -1, ErrFrameSize},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := layout.Reserve(tc.bank, tc.size, tc.suffix)
			if !errors.Is(err, tc.want) || !reflect.DeepEqual(got, Reservation{}) {
				t.Fatalf("Reserve = %#v, %v; want zero, %v", got, err, tc.want)
			}
		})
	}
}

func TestSizeBoundariesAndExactMaximumCapacity(t *testing.T) {
	metadata, _ := ftlmetadatalayout.New(4, 26, []int64{1, 3})
	layout, err := New(metadata, []int64{1}, []int64{3})
	if err != nil {
		t.Fatal(err)
	}
	for _, size := range []int64{16, 52, 53, 104, 105} {
		got, err := layout.Reserve(BankA, size, 0)
		if err != nil {
			t.Fatalf("size %d: %v", size, err)
		}
		wantFragments := int((size + 51) / 52)
		if len(got.Fragments) != wantFragments || got.Authority != (Slot{Block: 1, Page: int64(wantFragments)}) {
			t.Fatalf("size %d reservation %#v", size, got)
		}
	}
	got, err := layout.Reserve(BankA, ftlmetadatacheckpointrecord.MaxFrameSize, 1)
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Fragments) != 24 || got.Authority != (Slot{Block: 1, Page: 24}) || !reflect.DeepEqual(got.Suffix, []Slot{{Block: 1, Page: 25}}) {
		t.Fatalf("maximum reservation %#v", got)
	}
	other, err := layout.Reserve(BankB, 16, 0)
	if err != nil || other.Fragments[0].Block != 3 {
		t.Fatalf("other bank = %#v %v", other, err)
	}
}

func TestSuffixCapacityAndCoordinatesAcrossInterleavedBanks(t *testing.T) {
	metadata, err := ftlmetadatalayout.New(6, 3, []int64{1, 2, 3, 4})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := New(metadata, []int64{1, 4}, []int64{2, 3})
	if err != nil {
		t.Fatal(err)
	}
	for _, bank := range []Bank{BankA, BankB} {
		capacity, err := layout.SuffixCapacity(bank, 16)
		if err != nil || capacity != 4 {
			t.Fatalf("bank %d capacity = %d, %v; want 4", bank, capacity, err)
		}
		reservation, err := layout.Reserve(bank, 16, capacity)
		if err != nil {
			t.Fatalf("exact suffix fit bank %d: %v", bank, err)
		}
		blocks := []int64{1, 4}
		if bank == BankB {
			blocks = []int64{2, 3}
		}
		want := Reservation{
			Fragments: []Slot{{Block: blocks[0], Page: 0}},
			Authority: Slot{Block: blocks[0], Page: 1},
			Suffix: []Slot{
				{Block: blocks[0], Page: 2},
				{Block: blocks[1], Page: 0},
				{Block: blocks[1], Page: 1},
				{Block: blocks[1], Page: 2},
			},
		}
		if !reflect.DeepEqual(reservation, want) {
			t.Fatalf("bank %d exact reservation = %#v; want %#v", bank, reservation, want)
		}
		if refused, err := layout.Reserve(bank, 16, capacity+1); !errors.Is(err, ErrInsufficientSpace) || !reflect.DeepEqual(refused, Reservation{}) {
			t.Fatalf("bank %d over-capacity = %#v %v; want zero insufficient", bank, refused, err)
		}
	}
}

func TestSuffixCapacityExactFitAndMaximumFrame(t *testing.T) {
	metadata, _ := ftlmetadatalayout.New(3, 2, []int64{1, 2})
	layout, err := New(metadata, []int64{1}, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	if got, err := layout.SuffixCapacity(BankA, 16); err != nil || got != 0 {
		t.Fatalf("exact fit capacity = %d %v; want zero", got, err)
	}
	if got, err := layout.Reserve(BankA, 16, 0); err != nil || len(got.Suffix) != 0 {
		t.Fatalf("exact fit reserve = %#v %v", got, err)
	}

	wideMetadata, _ := ftlmetadatalayout.New(4, 26, []int64{1, 3})
	wide, err := New(wideMetadata, []int64{1}, []int64{3})
	if err != nil {
		t.Fatal(err)
	}
	capacity, err := wide.SuffixCapacity(BankA, ftlmetadatacheckpointrecord.MaxFrameSize)
	if err != nil || capacity != 1 {
		t.Fatalf("maximum-frame capacity = %d %v; want 1", capacity, err)
	}
	reservation, err := wide.Reserve(BankA, ftlmetadatacheckpointrecord.MaxFrameSize, capacity)
	if err != nil || len(reservation.Fragments) != 24 || reservation.Authority != (Slot{Block: 1, Page: 24}) || !reflect.DeepEqual(reservation.Suffix, []Slot{{Block: 1, Page: 25}}) {
		t.Fatalf("maximum-frame reservation = %#v %v", reservation, err)
	}
}

func TestSuffixCapacityErrorPrecedenceAndZero(t *testing.T) {
	var unconfigured Layout
	if got, err := unconfigured.SuffixCapacity(Bank(99), -1); !errors.Is(err, ErrUnconfigured) || got != 0 {
		t.Fatalf("unconfigured = %d %v", got, err)
	}
	metadata, _ := ftlmetadatalayout.New(4, 1, []int64{1, 2})
	layout, _ := New(metadata, []int64{1}, []int64{2})
	for _, tc := range []struct {
		name string
		bank Bank
		size int64
		want error
	}{
		{"invalid bank before frame", Bank(99), -1, ErrInvalidBank},
		{"frame bounds before capacity", BankA, -1, ErrFrameSize},
		{"frame above maximum", BankA, math.MaxInt64, ErrFrameSize},
		{"base capacity", BankA, ftlmetadatacheckpointrecord.MaxFrameSize, ErrInsufficientSpace},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := layout.SuffixCapacity(tc.bank, tc.size)
			if got != 0 || !errors.Is(err, tc.want) {
				t.Fatalf("SuffixCapacity = %d %v; want zero, %v", got, err, tc.want)
			}
		})
	}
}

func TestCleanSuffixCapacityIncludesAuthority(t *testing.T) {
	metadata, _ := ftlmetadatalayout.New(5, 3, []int64{1, 4})
	layout, err := New(metadata, []int64{1}, []int64{4})
	if err != nil {
		t.Fatal(err)
	}
	got, err := layout.SuffixCapacity(BankA, 16)
	if err != nil || got != 1 {
		t.Fatalf("authority slot must be counted: capacity=%d err=%v", got, err)
	}
}

func TestCleanSuffixCapacityUsesSelectedBank(t *testing.T) {
	metadata, err := ftlmetadatalayout.New(5, 3, []int64{1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := New(metadata, []int64{1}, []int64{2, 3})
	if err != nil {
		t.Fatal(err)
	}
	a, errA := layout.SuffixCapacity(BankA, 16)
	b, errB := layout.SuffixCapacity(BankB, 16)
	if errA != nil || errB != nil || a != 1 || b != 4 {
		t.Fatalf("selected bank capacities A=%d/%v B=%d/%v; want 1 and 4", a, errA, b, errB)
	}
}

func TestOutputSlicesAreDetached(t *testing.T) {
	metadata, _ := ftlmetadatalayout.New(4, 6, []int64{1, 2})
	layout, err := New(metadata, []int64{1}, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	first, err := layout.Reserve(BankA, 53, 2)
	if err != nil {
		t.Fatal(err)
	}
	if &first.Fragments[0] == &first.Suffix[0] {
		t.Fatal("reservation sections alias")
	}
	first.Fragments[0] = Slot{Block: 99, Page: 99}
	first.Suffix[0] = Slot{Block: 98, Page: 98}
	second, err := layout.Reserve(BankA, 53, 2)
	if err != nil {
		t.Fatal(err)
	}
	if second.Fragments[0] != (Slot{Block: 1, Page: 0}) || second.Suffix[0] != (Slot{Block: 1, Page: 3}) {
		t.Fatalf("earlier result mutated later result: %#v", second)
	}
}

func TestExhaustiveSmallBankPartitions(t *testing.T) {
	reserved := []int64{1, 2, 3, 4}
	metadata, err := ftlmetadatalayout.New(6, 3, reserved)
	if err != nil {
		t.Fatal(err)
	}
	for mask := 1; mask < 1<<len(reserved)-1; mask++ {
		a, b := make([]int64, 0), make([]int64, 0)
		for i, block := range reserved {
			if mask&(1<<i) != 0 {
				a = append(a, block)
			} else {
				b = append(b, block)
			}
		}
		layout, err := New(metadata, a, b)
		if err != nil {
			t.Fatalf("partition %#v/%#v: %v", a, b, err)
		}
		for _, bank := range []Bank{BankA, BankB} {
			for _, size := range []int64{16, 52, 53, 1220} {
				blocks := a
				if bank == BankB {
					blocks = b
				}
				gotCapacity, gotCapacityErr := layout.SuffixCapacity(bank, size)
				wantCapacity, wantCapacityErr := referenceSuffixCapacity(blocks, 3, size)
				if gotCapacity != wantCapacity || !sameErrClass(gotCapacityErr, wantCapacityErr) {
					t.Fatalf("mask=%04b bank=%d size=%d capacity=%d err=%v want=%d err=%v", mask, bank, size, gotCapacity, gotCapacityErr, wantCapacity, wantCapacityErr)
				}
				for suffix := int64(0); suffix <= 2; suffix++ {
					got, gotErr := layout.Reserve(bank, size, suffix)
					want, wantErr := referenceReserve(blocks, 3, size, suffix)
					if !reflect.DeepEqual(got, want) || !sameErrClass(gotErr, wantErr) {
						t.Fatalf("mask=%04b bank=%d size=%d suffix=%d got=%#v err=%v want=%#v err=%v", mask, bank, size, suffix, got, gotErr, want, wantErr)
					}
				}
			}
		}
	}
}

func FuzzReserve(f *testing.F) {
	for _, seed := range []struct {
		size   int64
		suffix int64
	}{{16, 0}, {53, 2}, {1220, 1}, {16, math.MaxInt64}} {
		f.Add(seed.size, seed.suffix)
	}
	metadata, _ := ftlmetadatalayout.New(4, 26, []int64{1, 3})
	layout, _ := New(metadata, []int64{1}, []int64{3})
	f.Fuzz(func(t *testing.T, size, suffix int64) {
		got, err := layout.Reserve(BankA, size, suffix)
		if err != nil {
			if !reflect.DeepEqual(got, Reservation{}) {
				t.Fatalf("nonzero refusal: %#v", got)
			}
			return
		}
		if size < 16 || size > 1220 || suffix < 0 {
			t.Fatal("accepted invalid size/count")
		}
		if int64(len(got.Fragments)) != (size+51)/52 || int64(len(got.Suffix)) != suffix {
			t.Fatalf("bad widths %#v", got)
		}
	})
}

func FuzzSuffixCapacity(f *testing.F) {
	for _, seed := range []struct {
		frame int64
		bank  uint8
	}{{16, 0}, {52, 1}, {53, 0}, {math.MaxInt64, 1}, {math.MinInt64, 0}} {
		f.Add(seed.frame, seed.bank)
	}
	metadata, _ := ftlmetadatalayout.New(3, 2, []int64{1, 2})
	layout, _ := New(metadata, []int64{1}, []int64{2})
	f.Fuzz(func(t *testing.T, frameBytes int64, bankValue uint8) {
		bank := Bank(bankValue)
		got, err := layout.SuffixCapacity(bank, frameBytes)
		var want int64
		var wantErr error
		switch {
		case bank != BankA && bank != BankB:
			wantErr = ErrInvalidBank
		case frameBytes < 16 || frameBytes > ftlmetadatacheckpointrecord.MaxFrameSize:
			wantErr = ErrFrameSize
		case (frameBytes+51)/52+1 > 2:
			wantErr = ErrInsufficientSpace
		default:
			want = 2 - (frameBytes+51)/52 - 1
		}
		if got != want || !sameErrClass(err, wantErr) {
			t.Fatalf("SuffixCapacity(%d,%d) = %d %v; want %d %v", frameBytes, bankValue, got, err, want, wantErr)
		}
	})
}

func referenceReserve(blocks []int64, ppb, size, suffix int64) (Reservation, error) {
	fragmentCount := (size + 51) / 52
	capacity := int64(len(blocks)) * ppb
	base := fragmentCount + 1
	if base > capacity || suffix > capacity-base {
		return Reservation{}, ErrInsufficientSpace
	}
	result := Reservation{Fragments: make([]Slot, int(fragmentCount)), Suffix: make([]Slot, int(suffix))}
	coords := make([]Slot, 0, int(base+suffix))
	for _, block := range blocks {
		for page := int64(0); page < ppb; page++ {
			coords = append(coords, Slot{Block: block, Page: page})
			if int64(len(coords)) == base+suffix {
				break
			}
		}
		if int64(len(coords)) == base+suffix {
			break
		}
	}
	copy(result.Fragments, coords[:fragmentCount])
	result.Authority = coords[fragmentCount]
	copy(result.Suffix, coords[base:])
	return result, nil
}

func referenceSuffixCapacity(blocks []int64, ppb, size int64) (int64, error) {
	fragments := (size + 51) / 52
	base := fragments + 1
	capacity := int64(len(blocks)) * ppb
	if base > capacity {
		return 0, ErrInsufficientSpace
	}
	return capacity - base, nil
}
func sameErrClass(a, b error) bool { return errors.Is(a, b) && errors.Is(b, a) }
