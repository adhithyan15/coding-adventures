package storagelsmversionedmemtable

import (
	"bytes"
	"errors"
	"math/rand"
	"reflect"
	"sync"
	"testing"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
)

func TestFrozenRunGetMatchesEverySnapshotInVersionModel(t *testing.T) {
	keys := [][]byte{nil, {0x00}, {0x00, 0xff}, {'a'}, {'a', 0x00}, {'a', 0x00, 1}, {0x80}, {0xff}}
	sequences := []uint64{0, 1, 2, 3, 7, 15, 128, internalkey.MaxSequence}
	for seed := range 24 {
		rng := rand.New(rand.NewSource(int64(91_003 + seed)))
		memtable := New()
		model := make([]modelEntry, 0)
		generations := make([]FrozenRun, 0)
		models := make([][]modelEntry, 0)
		for step := range 72 {
			key := keys[rng.Intn(len(keys))]
			sequence := sequences[rng.Intn(len(sequences))]
			kind := uint8(rng.Intn(2))
			value := []byte{byte(seed), byte(step), byte(rng.Intn(256))}
			if rng.Intn(4) == 0 {
				value = []byte{}
			}
			if kind == 0 {
				if err := memtable.Delete(key, sequence); err != nil {
					t.Fatal(err)
				}
			} else if err := memtable.Put(key, value, sequence); err != nil {
				t.Fatal(err)
			}
			model = modelReplace(model, key, sequence, kind, value)
			if step%9 == 0 {
				generations = append(generations, memtable.Freeze())
				models = append(models, cloneModel(model))
			}
		}
		generations = append(generations, memtable.Freeze())
		models = append(models, cloneModel(model))
		for generation, run := range generations {
			for _, key := range keys {
				for _, snapshot := range sequences {
					got, err := run.Get(key, snapshot)
					want := modelGet(models[generation], key, snapshot)
					if err != nil || got.Kind != want.Kind || got.Sequence != want.Sequence || !bytes.Equal(got.Value, want.Value) {
						t.Fatalf("seed=%d generation=%d key=%x snapshot=%d got=%+v err=%v want=%+v", seed, generation, key, snapshot, got, err, want)
					}
				}
			}
		}
	}
}

func TestFrozenRunGetValidationAndZeroResult(t *testing.T) {
	var empty FrozenRun
	if got, err := empty.Get([]byte("ok"), internalkey.MaxSequence+1); !errors.Is(err, internalkey.ErrSequenceOverflow) || !reflect.DeepEqual(got, ReadResult{}) {
		t.Fatalf("empty run invalid snapshot = %+v, %v, want zero and sequence error", got, err)
	}
	if got, err := empty.Get(make([]byte, internalkey.MaxEncodedKeyBytes-internalkey.TagBytes+1), 0); !errors.Is(err, internalkey.ErrEncodedKeyTooLarge) || !reflect.DeepEqual(got, ReadResult{}) {
		t.Fatalf("empty run oversized key = %+v, %v, want zero and width error", got, err)
	}
	for _, run := range []FrozenRun{{}, New().Freeze()} {
		got, err := run.Get(nil, 0)
		if err != nil || got.Kind != ReadMissing || got.Sequence != 0 || got.Value != nil {
			t.Errorf("valid empty lookup = %+v, %v, want missing", got, err)
		}
	}
}

func TestFrozenRunGetPreservesKindsEmptyValuesAndDuplicateReplacement(t *testing.T) {
	memtable := New()
	if err := memtable.Put([]byte("same"), []byte("old"), 4); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Delete([]byte("same"), 7); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Put([]byte("same"), []byte("same-sequence"), 7); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Put([]byte("same"), []byte("replaced"), 7); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Put([]byte("empty"), []byte{}, 0); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Delete([]byte("gone"), 0); err != nil {
		t.Fatal(err)
	}
	run := memtable.Freeze()
	for _, test := range []struct {
		key      []byte
		snapshot uint64
		kind     ReadKind
		sequence uint64
		value    []byte
	}{
		{key: []byte("same"), snapshot: 6, kind: ReadValue, sequence: 4, value: []byte("old")},
		{key: []byte("same"), snapshot: 7, kind: ReadValue, sequence: 7, value: []byte("replaced")},
		{key: []byte("empty"), snapshot: 0, kind: ReadValue, sequence: 0, value: []byte{}},
		{key: []byte("gone"), snapshot: 0, kind: ReadDeleted, sequence: 0},
		{key: []byte("absent"), snapshot: internalkey.MaxSequence, kind: ReadMissing},
	} {
		got, err := run.Get(test.key, test.snapshot)
		if err != nil || got.Kind != test.kind || got.Sequence != test.sequence || !bytes.Equal(got.Value, test.value) {
			t.Errorf("Get(%x,%d) = %+v, %v; want kind=%s seq=%d value=%x", test.key, test.snapshot, got, err, readKindName(test.kind), test.sequence, test.value)
		}
		if test.kind != ReadValue && got.Value != nil {
			t.Errorf("non-value result contains bytes: %+v", got)
		}
	}
}

func TestFrozenRunGetDetachesReturnedValuesAndKeepsGenerations(t *testing.T) {
	memtable := New()
	key := []byte{0, 'k', 0xff}
	value := []byte{0, 1, 0xff}
	if err := memtable.Put(key, value, internalkey.MaxSequence); err != nil {
		t.Fatal(err)
	}
	first := memtable.Freeze()
	key[0], value[0] = 0xee, 0xee
	if err := memtable.Put([]byte{0, 'k', 0xff}, []byte("later"), internalkey.MaxSequence); err != nil {
		t.Fatal(err)
	}
	second := memtable.Freeze()
	got, err := first.Get([]byte{0, 'k', 0xff}, internalkey.MaxSequence)
	if err != nil || got.Kind != ReadValue || got.Sequence != internalkey.MaxSequence || !bytes.Equal(got.Value, []byte{0, 1, 0xff}) {
		t.Fatalf("earlier generation lookup = %+v, %v", got, err)
	}
	got.Value[0] = 0xaa
	stable, err := first.Get([]byte{0, 'k', 0xff}, internalkey.MaxSequence)
	if err != nil || !bytes.Equal(stable.Value, []byte{0, 1, 0xff}) {
		t.Fatalf("mutating returned bytes changed frozen run: %+v, %v", stable, err)
	}
	newer, err := second.Get([]byte{0, 'k', 0xff}, internalkey.MaxSequence)
	if err != nil || !bytes.Equal(newer.Value, []byte("later")) {
		t.Fatalf("later generation lookup = %+v, %v", newer, err)
	}
}

func TestFrozenRunGetConcurrentWithSourceWrites(t *testing.T) {
	memtable := New()
	for index := range 256 {
		key := []byte{byte(index >> 8), byte(index)}
		if err := memtable.Put(key, []byte{byte(index), 0xa5}, uint64(index)); err != nil {
			t.Fatal(err)
		}
	}
	run := memtable.Freeze()
	var workers sync.WaitGroup
	workers.Add(8)
	for worker := range 8 {
		go func(worker int) {
			defer workers.Done()
			for repeat := range 500 {
				index := (worker*67 + repeat*29) % 256
				key := []byte{byte(index >> 8), byte(index)}
				got, err := run.Get(key, internalkey.MaxSequence)
				if err != nil || got.Kind != ReadValue || got.Sequence != uint64(index) || !bytes.Equal(got.Value, []byte{byte(index), 0xa5}) {
					t.Errorf("worker=%d repeat=%d Get(%x) = %+v, %v", worker, repeat, key, got, err)
					return
				}
				if len(got.Value) != 0 {
					got.Value[0] ^= 0xff
				}
			}
		}(worker)
	}
	for sequence := range 500 {
		key := []byte{byte(sequence >> 8), byte(sequence)}
		if err := memtable.Put(key, []byte{byte(sequence), 0x5a}, uint64(10_000+sequence)); err != nil {
			t.Fatal(err)
		}
	}
	workers.Wait()
}

func TestFrozenRunGetAllocationsDoNotScaleWithRunLength(t *testing.T) {
	makeRun := func(entries int) FrozenRun {
		table := New()
		for index := range entries {
			key := []byte{byte(index >> 8), byte(index)}
			if err := table.Put(key, []byte{byte(index), 1, 2, 3}, uint64(index)); err != nil {
				t.Fatal(err)
			}
		}
		return table.Freeze()
	}
	small := makeRun(8)
	large := makeRun(16_384)
	query := []byte{0x00, 0x03}
	measure := func(run FrozenRun) float64 {
		return testing.AllocsPerRun(100, func() {
			if result, err := run.Get(query, internalkey.MaxSequence); err != nil || result.Kind != ReadValue {
				panic("fixture lookup failed")
			}
		})
	}
	smallAllocs, largeAllocs := measure(small), measure(large)
	if largeAllocs > smallAllocs {
		t.Fatalf("lookup allocations scaled with run length: small=%g large=%g", smallAllocs, largeAllocs)
	}
}

func cloneModel(entries []modelEntry) []modelEntry {
	cloned := make([]modelEntry, len(entries))
	for index, entry := range entries {
		cloned[index] = modelEntry{
			userKey: bytes.Clone(entry.userKey),
			seq:     entry.seq,
			kind:    entry.kind,
			value:   bytes.Clone(entry.value),
		}
	}
	return cloned
}

func FuzzFrozenRunGetMatchesVersionMap(f *testing.F) {
	f.Add([]byte{0, 0, 1, 'x', 1, 1, 2, 'a', 2, 2, 1, 'b', 3, 0, 0, 'x'})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, operations []byte) {
		if len(operations) > 128 {
			operations = operations[:128]
		}
		keys := [][]byte{nil, {0x00}, {'a'}, {'a', 0}, {0xff}}
		snapshots := []uint64{0, 1, 2, 3, 7, internalkey.MaxSequence}
		table := New()
		model := make([]modelEntry, 0)
		for offset := 0; offset+3 < len(operations); offset += 4 {
			key := keys[int(operations[offset])%len(keys)]
			sequence := uint64(operations[offset+1] % 8)
			kind := uint8(operations[offset+2] % 2)
			value := []byte{operations[offset+3]}
			if kind == 0 {
				if err := table.Delete(key, sequence); err != nil {
					t.Fatal(err)
				}
			} else if err := table.Put(key, value, sequence); err != nil {
				t.Fatal(err)
			}
			model = modelReplace(model, key, sequence, kind, value)
		}
		run := table.Freeze()
		for _, key := range keys {
			for _, snapshot := range snapshots {
				got, err := run.Get(key, snapshot)
				want := modelGet(model, key, snapshot)
				if err != nil || got.Kind != want.Kind || got.Sequence != want.Sequence || !bytes.Equal(got.Value, want.Value) {
					t.Fatalf("key=%x snapshot=%d got=%+v err=%v want=%+v", key, snapshot, got, err, want)
				}
			}
		}
	})
}
