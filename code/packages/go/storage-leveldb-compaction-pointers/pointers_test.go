package storageleveldbcompactionpointers

import (
	"bytes"
	"errors"
	"math"
	"reflect"
	"sync"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var allocationSink Pointers

func TestZeroAndEmptyEdit(t *testing.T) {
	var zero Pointers
	for level := uint32(0); level < 8; level++ {
		key, ok := zero.At(level)
		if key != nil || ok {
			t.Fatalf("zero.At(%d) = %x, %v", level, key, ok)
		}
	}
	got, err := zero.Apply(storageleveldbversionedit.Edit{})
	if err != nil || !reflect.DeepEqual(got, zero) {
		t.Fatalf("empty Apply = %#v, %v", got, err)
	}
}

func TestOrderedDeclarationsOverwriteAndIgnoreOtherEditFields(t *testing.T) {
	first := internalKey("first", 7, storageleveldbinternalkey.Value)
	second := internalKey("second", 9, storageleveldbinternalkey.Deletion)
	third := internalKey("third", math.MaxUint64>>8, storageleveldbinternalkey.Value)
	edit := storageleveldbversionedit.Edit{
		Comparator:   storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("ignored")},
		LogNumber:    storageleveldbversionedit.OptionalNumber{Present: true, Value: 12},
		DeletedFiles: []storageleveldbversionedit.DeletedFile{{Level: 2, Number: 45}},
		NewFiles:     []storageleveldbversionedit.NewFile{{Level: 3, Number: 8}},
		CompactPointers: []storageleveldbversionedit.CompactPointer{
			{Level: 4, Key: first},
			{Level: 1, Key: second},
			{Level: 4, Key: third},
		},
	}

	got, err := (Pointers{}).Apply(edit)
	if err != nil {
		t.Fatal(err)
	}
	if actual, ok := got.At(4); !ok || !bytes.Equal(actual, third) {
		t.Fatalf("repeated level did not keep last key: %x, %v", actual, ok)
	}
	if actual, ok := got.At(1); !ok || !bytes.Equal(actual, second) {
		t.Fatalf("level 1 = %x, %v", actual, ok)
	}
	for _, level := range []uint32{0, 2, 3, 5, 6} {
		if actual, ok := got.At(level); actual != nil || ok {
			t.Fatalf("unmentioned level %d = %x, %v", level, actual, ok)
		}
	}
}

func TestLevelValidationPrecedesKeyParsingAndRefusalIsAtomic(t *testing.T) {
	base, err := (Pointers{}).Apply(storageleveldbversionedit.Edit{
		CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 0, Key: internalKey("base", 1, storageleveldbinternalkey.Value)}},
	})
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		name string
		late storageleveldbversionedit.CompactPointer
		want error
	}{
		{name: "level before malformed key", late: storageleveldbversionedit.CompactPointer{Level: 7, Key: []byte{1}}, want: ErrLevel},
		{name: "parser error preserved", late: storageleveldbversionedit.CompactPointer{Level: 6, Key: []byte{1}}, want: storageleveldbinternalkey.ErrTruncated},
	} {
		t.Run(test.name, func(t *testing.T) {
			edit := storageleveldbversionedit.Edit{CompactPointers: []storageleveldbversionedit.CompactPointer{
				{Level: 2, Key: internalKey("unpublished", 2, storageleveldbinternalkey.Value)}, test.late,
			}}
			got, err := base.Apply(edit)
			if err != test.want {
				t.Fatalf("Apply error = %v, want identity %v", err, test.want)
			}
			if !reflect.DeepEqual(got, base) {
				t.Fatalf("refusal changed snapshot: %#v, want %#v", got, base)
			}
			if key, ok := got.At(2); key != nil || ok {
				t.Fatalf("partial pointer escaped: %x, %v", key, ok)
			}
			if errors.Is(err, ErrLevel) != (test.want == ErrLevel) {
				t.Fatalf("wrong invalid-level classification: %v", err)
			}
		})
	}
}

func TestInputAndAccessorBytesAreDetachedAndOldSnapshotsPersist(t *testing.T) {
	key := internalKey("owned", 15, storageleveldbinternalkey.Value)
	old, err := (Pointers{}).Apply(storageleveldbversionedit.Edit{
		CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 3, Key: key}},
	})
	if err != nil {
		t.Fatal(err)
	}
	want := bytes.Clone(key)
	key[0] ^= 0xff
	editKey, ok := old.At(3)
	if !ok || !bytes.Equal(editKey, want) {
		t.Fatalf("input mutation changed pointer: %x, %v", editKey, ok)
	}
	editKey[0] ^= 0xff
	if actual, ok := old.At(3); !ok || !bytes.Equal(actual, want) {
		t.Fatalf("accessor mutation changed snapshot: %x, %v", actual, ok)
	}

	newKey := internalKey("new", 16, storageleveldbinternalkey.Deletion)
	newer, err := old.Apply(storageleveldbversionedit.Edit{
		CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 3, Key: newKey}},
	})
	if err != nil {
		t.Fatal(err)
	}
	if got, _ := old.At(3); !bytes.Equal(got, want) {
		t.Fatalf("new snapshot modified old value: %x", got)
	}
	if got, _ := newer.At(3); !bytes.Equal(got, newKey) {
		t.Fatalf("new snapshot = %x, want %x", got, newKey)
	}
}

func TestApplyValidatesBeforeAllocatingAndClonesOnlyFinalAssignment(t *testing.T) {
	edit := storageleveldbversionedit.Edit{CompactPointers: []storageleveldbversionedit.CompactPointer{
		{Level: 2, Key: internalKey("first", 1, storageleveldbinternalkey.Value)},
		{Level: 2, Key: internalKey("second", 2, storageleveldbinternalkey.Value)},
		{Level: 2, Key: internalKey("final", 3, storageleveldbinternalkey.Deletion)},
	}}
	allocations := testing.AllocsPerRun(100, func() {
		allocationSink, _ = (Pointers{}).Apply(edit)
	})
	if allocations != 1 {
		t.Fatalf("three overwrites allocated %.1f objects, want one final key clone", allocations)
	}

	lateRefusal := storageleveldbversionedit.Edit{CompactPointers: []storageleveldbversionedit.CompactPointer{
		{Level: 2, Key: internalKey("valid", 1, storageleveldbinternalkey.Value)},
		{Level: 7, Key: []byte{1}},
	}}
	allocations = testing.AllocsPerRun(100, func() {
		allocationSink, _ = (Pointers{}).Apply(lateRefusal)
	})
	if allocations != 0 {
		t.Fatalf("late refusal allocated %.1f objects, want zero", allocations)
	}
}

func TestCopiesSupportConcurrentReadsWhileNewSnapshotIsBuilt(t *testing.T) {
	key := internalKey("parallel", 2, storageleveldbinternalkey.Value)
	base, err := (Pointers{}).Apply(storageleveldbversionedit.Edit{
		CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 5, Key: key}},
	})
	if err != nil {
		t.Fatal(err)
	}
	var wait sync.WaitGroup
	for worker := 0; worker < 8; worker++ {
		wait.Add(1)
		go func() {
			defer wait.Done()
			for count := 0; count < 100; count++ {
				if got, ok := base.At(5); !ok || !bytes.Equal(got, key) {
					t.Errorf("concurrent read = %x, %v", got, ok)
					return
				}
			}
		}()
	}
	_, err = base.Apply(storageleveldbversionedit.Edit{
		CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 5, Key: internalKey("replacement", 3, storageleveldbinternalkey.Value)}},
	})
	if err != nil {
		t.Fatal(err)
	}
	wait.Wait()
}

func FuzzApplyPointers(f *testing.F) {
	for _, seed := range [][]byte{
		{}, {0}, {1, 2, 3}, bytes.Repeat([]byte{0xff}, 16),
	} {
		f.Add(seed, uint8(3))
	}
	f.Fuzz(func(t *testing.T, wire []byte, encodedLevel uint8) {
		if len(wire) > 4096 {
			t.Skip()
		}
		level := uint32(encodedLevel % 9)
		before := bytes.Clone(wire)
		base := Pointers{}
		got, err := base.Apply(storageleveldbversionedit.Edit{
			CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: level, Key: wire}},
		})
		if !bytes.Equal(wire, before) {
			t.Fatal("Apply changed caller key bytes")
		}
		if level >= 7 {
			if err != ErrLevel || !reflect.DeepEqual(got, base) {
				t.Fatalf("invalid level result = %#v, %v", got, err)
			}
			return
		}
		_, parseErr := storageleveldbinternalkey.Parse(wire)
		if parseErr != nil {
			if err != parseErr || !reflect.DeepEqual(got, base) {
				t.Fatalf("parse refusal = %#v, %v, want %v", got, err, parseErr)
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		actual, ok := got.At(level)
		if !ok || !bytes.Equal(actual, wire) {
			t.Fatalf("accepted key = %x, %v", actual, ok)
		}
		actual[0] ^= 0xff
		if retained, _ := got.At(level); !bytes.Equal(retained, wire) {
			t.Fatalf("accessor exposed internal bytes: %x", retained)
		}
	})
}

func internalKey(user string, sequence uint64, kind storageleveldbinternalkey.Kind) []byte {
	wire, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte(user), Sequence: sequence, Kind: kind})
	if err != nil {
		panic(err)
	}
	return wire
}
