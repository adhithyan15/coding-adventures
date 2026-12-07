package storageleveldbfilerange

import (
	"bytes"
	"encoding/binary"
	"math"
	"sync"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

func internal(user []byte, sequence uint64, kind byte) []byte {
	result := make([]byte, len(user)+8)
	copy(result, user)
	binary.LittleEndian.PutUint64(result[len(user):], sequence<<8|uint64(kind))
	return result
}

func declaration(level uint32, number uint64, smallest, largest []byte) storageleveldbversionedit.NewFile {
	return storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: math.MaxUint64,
		Smallest: smallest, Largest: largest,
	}
}

func mustFile(t *testing.T, entry storageleveldbversionedit.NewFile) File {
	t.Helper()
	file, err := New(entry)
	if err != nil {
		t.Fatal(err)
	}
	return file
}

func isZeroFile(file File) bool {
	return !file.configured && file.level == 0 && file.number == 0 && file.size == 0 && file.smallest == nil && file.largest == nil
}

func TestNewPreservesExactEntryAndDetachesInputAndOutput(t *testing.T) {
	smallest := internal([]byte{0, 0xff, 'a'}, math.MaxUint64>>8, 1)
	largest := internal([]byte("z"), 0, 0)
	entry := declaration(6, math.MaxUint64, smallest, largest)
	entry.FileSize = math.MaxUint64
	file, err := New(entry)
	if err != nil {
		t.Fatal(err)
	}
	for i := range entry.Smallest {
		entry.Smallest[i] ^= 0xff
	}
	for i := range entry.Largest {
		entry.Largest[i] ^= 0xff
	}
	got := file.Entry()
	if got.Level != 6 || got.Number != math.MaxUint64 || got.FileSize != math.MaxUint64 {
		t.Fatalf("Entry scalar fields = %#v", got)
	}
	if !bytes.Equal(got.Smallest, internal([]byte{0, 0xff, 'a'}, math.MaxUint64>>8, 1)) || !bytes.Equal(got.Largest, internal([]byte("z"), 0, 0)) {
		t.Fatalf("Entry boundaries changed: %#v", got)
	}
	got.Smallest[0] = 99
	got.Largest[0] = 99
	again := file.Entry()
	if !bytes.Equal(again.Smallest, internal([]byte{0, 0xff, 'a'}, math.MaxUint64>>8, 1)) || !bytes.Equal(again.Largest, internal([]byte("z"), 0, 0)) {
		t.Fatal("Entry returned storage owned by File")
	}
}

func TestZeroFileEntryIsZero(t *testing.T) {
	if got := (File{}).Entry(); got.Level != 0 || got.Number != 0 || got.FileSize != 0 || got.Smallest != nil || got.Largest != nil {
		t.Fatalf("zero Entry = %#v", got)
	}
	if got, ok := (File{}).Metadata(); got != (Metadata{}) || ok {
		t.Fatalf("zero Metadata = %#v, %v", got, ok)
	}
}

var metadataSink Metadata
var metadataSinkOK bool
var userBoundsSinkSmallest int
var userBoundsSinkLargest int
var largestKeySink int

func TestMetadataExactWidthAndAllocationFree(t *testing.T) {
	file := mustFile(t, declaration(6, math.MaxUint64, internal([]byte("a"), math.MaxUint64>>8, 1), internal([]byte("z"), 0, 0)))
	entry := file.Entry()
	entry.FileSize = math.MaxUint64
	file = mustFile(t, entry)
	want := Metadata{Level: 6, Number: math.MaxUint64, FileSize: math.MaxUint64}
	if got, ok := file.Metadata(); got != want || !ok {
		t.Fatalf("Metadata = %#v, %v; want %#v, true", got, ok, want)
	}
	allocations := testing.AllocsPerRun(1000, func() {
		metadataSink, metadataSinkOK = file.Metadata()
	})
	if allocations != 0 || metadataSink != want || !metadataSinkOK {
		t.Fatalf("Metadata allocated %.2f times or returned %#v/%v", allocations, metadataSink, metadataSinkOK)
	}
}

func TestCompareUserBoundsUsesOnlyUserKeyBytes(t *testing.T) {
	file := mustFile(t, declaration(3, 9,
		internal([]byte("same"), 99, 1),
		internal([]byte("same"), 0, 0),
	))
	if small, large, err := file.CompareUserBounds([]byte("same")); small != 0 || large != 0 || err != nil {
		t.Fatalf("same user at different tags = %d/%d, %v", small, large, err)
	}
	for _, test := range []struct {
		user        []byte
		wantSmall   int
		wantLargest int
	}{
		{user: []byte("sam"), wantSmall: -1, wantLargest: -1},
		{user: []byte("same\x00"), wantSmall: 1, wantLargest: 1},
		{user: []byte{0, 0xff}, wantSmall: -1, wantLargest: -1},
		{user: []byte("z"), wantSmall: 1, wantLargest: 1},
	} {
		small, large, err := file.CompareUserBounds(test.user)
		if small != test.wantSmall || large != test.wantLargest || err != nil {
			t.Fatalf("CompareUserBounds(%x)=%d/%d,%v, want %d/%d", test.user, small, large, err, test.wantSmall, test.wantLargest)
		}
	}

	emptyBounds := mustFile(t, declaration(0, 0, internal(nil, 9, 1), internal([]byte{0}, 0, 0)))
	if small, large, err := emptyBounds.CompareUserBounds(nil); small != 0 || large != -1 || err != nil {
		t.Fatalf("empty/binary comparison=%d/%d,%v", small, large, err)
	}
}

func TestCompareLargestKeyUsesInternalOrderAndExactErrors(t *testing.T) {
	largest := internal([]byte{0, 0xff, 'k'}, 8, 1)
	file := mustFile(t, declaration(2, 3, internal(nil, 1, 1), largest))
	for _, test := range []struct {
		probe []byte
		want  int
	}{
		{probe: internal([]byte{0, 0xff, 'k'}, 7, 1), want: -1},
		{probe: internal([]byte{0, 0xff, 'k'}, 8, 0), want: -1},
		{probe: internal([]byte{0, 0xff, 'j'}, 9, 1), want: 1},
		{probe: internal([]byte{0, 0xff, 'k'}, 9, 1), want: 1},
	} {
		got, err := file.CompareLargestKey(test.probe)
		if got != test.want || err != nil {
			t.Fatalf("CompareLargestKey(%x)=%d,%v, want %d", test.probe, got, err, test.want)
		}
	}
	badKind := internal([]byte("k"), 1, 1)
	badKind[len(badKind)-8] = 2
	if got, err := file.CompareLargestKey(badKind); got != 0 || err != storageleveldbinternalkey.ErrKind {
		t.Fatalf("malformed probe = %d,%v", got, err)
	}
	if got, err := file.CompareLargestKey([]byte{1}); got != 0 || err != storageleveldbinternalkey.ErrTruncated {
		t.Fatalf("truncated probe = %d,%v", got, err)
	}
	if small, large, err := (File{}).CompareUserBounds([]byte{0}); small != 0 || large != 0 || err != ErrUnconfigured {
		t.Fatalf("zero user bounds = %d/%d,%v", small, large, err)
	}
	if got, err := (File{}).CompareLargestKey([]byte{1}); got != 0 || err != ErrUnconfigured {
		t.Fatalf("zero largest comparison = %d,%v", got, err)
	}
}

func TestBoundaryProbesAreAllocationFree(t *testing.T) {
	file := mustFile(t, declaration(5, 99, internal([]byte{0, 0xff, 'a'}, 9, 1), internal([]byte("z"), 0, 0)))
	probe := internal([]byte("m"), 7, 1)
	if allocations := testing.AllocsPerRun(1000, func() {
		userBoundsSinkSmallest, userBoundsSinkLargest, _ = file.CompareUserBounds([]byte("m"))
		largestKeySink, _ = file.CompareLargestKey(probe)
	}); allocations != 0 {
		t.Fatalf("boundary comparisons allocated %.2f times", allocations)
	}
}

func TestConcurrentBoundaryProbes(t *testing.T) {
	file := mustFile(t, declaration(6, 4, internal([]byte{0, 0xff}, 9, 1), internal([]byte("z"), 0, 0)))
	probe := internal([]byte("m"), 5, 1)
	var group sync.WaitGroup
	for worker := 0; worker < 24; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 100; i++ {
				small, large, err := file.CompareUserBounds([]byte("m"))
				order, orderErr := file.CompareLargestKey(probe)
				if small <= 0 || large >= 0 || err != nil || order <= 0 || orderErr != nil {
					t.Errorf("concurrent probes = %d/%d/%v and %d/%v", small, large, err, order, orderErr)
					return
				}
			}
		}()
	}
	group.Wait()
}

func TestConcurrentMetadataAndDetachedEntryObservations(t *testing.T) {
	file := mustFile(t, declaration(5, 0, internal([]byte("key"), 7, 1), internal([]byte("key"), 7, 1)))
	want := Metadata{Level: 5, Number: 0, FileSize: math.MaxUint64}
	var group sync.WaitGroup
	for worker := 0; worker < 24; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 50; i++ {
				metadata, ok := file.Metadata()
				entry := file.Entry()
				if !ok || metadata != want || entry.Level != want.Level || entry.Number != want.Number || entry.FileSize != want.FileSize || entry.Smallest[0] != 'k' {
					t.Errorf("concurrent observation = %#v/%v, %#v", metadata, ok, entry)
					return
				}
			}
		}()
	}
	group.Wait()
}

func TestNewValidationOrderAndExactCodecErrors(t *testing.T) {
	if file, err := New(declaration(7, 1, []byte{1}, []byte{2})); !isZeroFile(file) || err != ErrLevel {
		t.Fatalf("bad level = %#v, %v", file, err)
	}
	badSmall, badLarge := []byte{1}, []byte{2}
	if file, err := New(declaration(0, 1, badSmall, badLarge)); !isZeroFile(file) || err != storageleveldbinternalkey.ErrTruncated {
		t.Fatalf("smallest refusal = %#v, %v", file, err)
	}
	good := internal([]byte("a"), 1, 1)
	badKind := internal([]byte("z"), 1, 1)
	badKind[len(badKind)-8] = 2
	if file, err := New(declaration(0, 1, good, badKind)); !isZeroFile(file) || err != storageleveldbinternalkey.ErrKind {
		t.Fatalf("largest refusal = %#v, %v", file, err)
	}
	inverted := declaration(0, 1, internal([]byte("z"), 0, 0), internal([]byte("a"), 0, 0))
	if file, err := New(inverted); !isZeroFile(file) || err != ErrInvertedRange {
		t.Fatalf("inverted range = %#v, %v", file, err)
	}
}

func TestCompareSmallestUsesInternalOrderThenAscendingNumber(t *testing.T) {
	key := internal([]byte("same"), 8, 1)
	lower := mustFile(t, declaration(4, 3, key, internal([]byte("z"), 0, 0)))
	higherNumber := mustFile(t, declaration(0, 9, key, internal([]byte("z"), 0, 0)))
	if got, err := CompareSmallest(lower, higherNumber); got != -1 || err != nil {
		t.Fatalf("number tie break = %d, %v", got, err)
	}
	if got, err := CompareSmallest(lower, lower); got != 0 || err != nil {
		t.Fatalf("equal files = %d, %v", got, err)
	}
	other := mustFile(t, declaration(6, 0, internal([]byte("a"), 0, 1), internal([]byte("z"), 0, 0)))
	if got, err := CompareSmallest(other, lower); got != -1 || err != nil {
		t.Fatalf("smallest-key comparison = %d, %v", got, err)
	}
	if got, err := CompareSmallest(File{}, lower); got != 0 || err != ErrUnconfigured {
		t.Fatalf("zero left = %d, %v", got, err)
	}
	if got, err := CompareSmallest(lower, File{}); got != 0 || err != ErrUnconfigured {
		t.Fatalf("zero right = %d, %v", got, err)
	}
}

func TestOverlapsInclusivePointAndSeparatedRanges(t *testing.T) {
	left := mustFile(t, declaration(0, 1, internal([]byte("a"), 8, 1), internal([]byte("b"), 1, 0)))
	touching := mustFile(t, declaration(6, 2, internal([]byte("b"), 1, 0), internal([]byte("c"), 0, 1)))
	if got, err := Overlaps(left, touching); !got || err != nil {
		t.Fatalf("equal inclusive boundary = %v, %v", got, err)
	}
	point := internal([]byte{0, 0xff}, 7, 1)
	pointFile := mustFile(t, declaration(2, 0, point, point))
	if got, err := Overlaps(pointFile, pointFile); !got || err != nil {
		t.Fatalf("equal point ranges = %v, %v", got, err)
	}
	separate := mustFile(t, declaration(0, 3, internal([]byte("x"), 0, 1), internal([]byte("z"), 0, 1)))
	if got, err := Overlaps(left, separate); got || err != nil {
		t.Fatalf("disjoint ranges = %v, %v", got, err)
	}
	if got, err := Overlaps(separate, left); got || err != nil {
		t.Fatalf("reverse disjoint ranges = %v, %v", got, err)
	}
	if got, err := Overlaps(File{}, left); got || err != ErrUnconfigured {
		t.Fatalf("zero left = %v, %v", got, err)
	}
	if got, err := Overlaps(left, File{}); got || err != ErrUnconfigured {
		t.Fatalf("zero right = %v, %v", got, err)
	}
}

func TestConcurrentReadOnlyComparisons(t *testing.T) {
	left := mustFile(t, declaration(0, 1, internal([]byte("a"), 4, 1), internal([]byte("m"), 0, 1)))
	right := mustFile(t, declaration(0, 2, internal([]byte("n"), 5, 1), internal([]byte("z"), 0, 1)))
	var group sync.WaitGroup
	for worker := 0; worker < 24; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 100; i++ {
				if order, err := CompareSmallest(left, right); err != nil || order >= 0 {
					t.Errorf("CompareSmallest = %d, %v", order, err)
					return
				}
				if overlap, err := Overlaps(left, right); err != nil || overlap {
					t.Errorf("Overlaps = %v, %v", overlap, err)
					return
				}
			}
		}()
	}
	group.Wait()
}

func FuzzFileRange(f *testing.F) {
	f.Add(uint32(0), uint64(1), []byte("a"), uint64(4), uint8(1), []byte("z"), uint64(0), uint8(0))
	f.Add(uint32(6), uint64(math.MaxUint64), []byte{}, uint64(0), uint8(0), []byte{0xff}, uint64(0), uint8(1))
	f.Add(uint32(7), uint64(0), []byte("a"), uint64(0), uint8(1), []byte("z"), uint64(0), uint8(1))
	f.Fuzz(func(t *testing.T, level uint32, number uint64, smallUser []byte, smallSequence uint64, smallKind uint8, largeUser []byte, largeSequence uint64, largeKind uint8) {
		if len(smallUser) > 4096 || len(largeUser) > 4096 {
			t.Skip()
		}
		small := internal(smallUser, smallSequence&((1<<56)-1), smallKind)
		large := internal(largeUser, largeSequence&((1<<56)-1), largeKind)
		entry := declaration(level, number, small, large)
		got, err := New(entry)
		if level > 6 {
			if !isZeroFile(got) || err != ErrLevel {
				t.Fatalf("bad-level New = %#v, %v", got, err)
			}
			return
		}
		if smallKind > 1 {
			if !isZeroFile(got) || err != storageleveldbinternalkey.ErrKind {
				t.Fatalf("small-key New = %#v, %v", got, err)
			}
			return
		}
		if largeKind > 1 {
			if !isZeroFile(got) || err != storageleveldbinternalkey.ErrKind {
				t.Fatalf("large-key New = %#v, %v", got, err)
			}
			return
		}
		order, compareErr := storageleveldbinternalkey.Compare(small, large)
		if order > 0 {
			if !isZeroFile(got) || err != ErrInvertedRange {
				t.Fatalf("inverted New = %#v, %v", got, err)
			}
			return
		}
		if err != nil || compareErr != nil {
			t.Fatalf("valid New = %#v, %v / compare %v", got, err, compareErr)
		}
		out := got.Entry()
		if out.Number != number || out.Level != level || !bytes.Equal(out.Smallest, small) || !bytes.Equal(out.Largest, large) {
			t.Fatalf("Entry mismatch: %#v", out)
		}
	})
}

func FuzzFileBoundaryProbes(f *testing.F) {
	f.Add([]byte("m"), []byte("a"), uint64(9), uint8(1), []byte("z"), uint64(0), uint8(0), uint64(3), uint8(1))
	f.Add([]byte{0, 0xff}, []byte{}, uint64(0), uint8(0), []byte{0xff}, uint64(1), uint8(1), uint64(0), uint8(0))
	f.Fuzz(func(t *testing.T, user, smallestUser []byte, smallestSeq uint64, smallestKind uint8, largestUser []byte, largestSeq uint64, largestKind uint8, probeSeq uint64, probeKind uint8) {
		if len(user) > 256 || len(smallestUser) > 256 || len(largestUser) > 256 {
			t.Skip()
		}
		smallest := internal(smallestUser, smallestSeq&((1<<56)-1), smallestKind%2)
		largest := internal(largestUser, largestSeq&((1<<56)-1), largestKind%2)
		if order, err := storageleveldbinternalkey.Compare(smallest, largest); err != nil || order > 0 {
			smallest, largest = largest, smallest
		}
		file := mustFile(t, declaration(0, 0, smallest, largest))
		gotSmall, gotLarge, err := file.CompareUserBounds(user)
		parsedSmall, _ := storageleveldbinternalkey.Parse(smallest)
		parsedLarge, _ := storageleveldbinternalkey.Parse(largest)
		wantSmall := bytes.Compare(user, parsedSmall.UserKey)
		wantLarge := bytes.Compare(user, parsedLarge.UserKey)
		if err != nil || gotSmall != wantSmall || gotLarge != wantLarge {
			t.Fatalf("CompareUserBounds=%d/%d,%v; want %d/%d", gotSmall, gotLarge, err, wantSmall, wantLarge)
		}
		probe := internal(user, probeSeq&((1<<56)-1), probeKind%2)
		got, err := file.CompareLargestKey(probe)
		want, wantErr := referenceInternalCompare(largest, probe)
		if err != wantErr || got != want {
			t.Fatalf("CompareLargestKey=%d,%v; want %d,%v", got, err, want, wantErr)
		}
	})
}

func referenceInternalCompare(left, right []byte) (int, error) {
	if len(left) < 8 || len(right) < 8 {
		return 0, storageleveldbinternalkey.ErrTruncated
	}
	leftEnd := len(left) - 8
	rightEnd := len(right) - 8
	if order := bytes.Compare(left[:leftEnd], right[:rightEnd]); order != 0 {
		return order, nil
	}
	leftTag := binary.LittleEndian.Uint64(left[leftEnd:])
	rightTag := binary.LittleEndian.Uint64(right[rightEnd:])
	leftKind, rightKind := leftTag&0xff, rightTag&0xff
	if leftKind > 1 || rightKind > 1 {
		return 0, storageleveldbinternalkey.ErrKind
	}
	leftSequence, rightSequence := leftTag>>8, rightTag>>8
	if leftSequence > rightSequence || (leftSequence == rightSequence && leftKind > rightKind) {
		return -1, nil
	}
	if leftSequence < rightSequence || (leftSequence == rightSequence && leftKind < rightKind) {
		return 1, nil
	}
	return 0, nil
}
