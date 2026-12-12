package storagelsmversionedmemtable

import (
	"bytes"
	_ "embed"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"math/rand"
	"sort"
	"strconv"
	"sync"
	"testing"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
)

const (
	modelTagBytes           = 8
	modelMaxSequence uint64 = 1<<56 - 1
)

//go:embed testdata/frozen_run_trace.json
var frozenRunTrace []byte

type frozenTraceWrite struct {
	Action   string `json:"action"`
	KeyHex   string `json:"key_hex"`
	ValueHex string `json:"value_hex,omitempty"`
	Sequence uint64 `json:"sequence,string"`
}

type frozenTraceEntry struct {
	InternalKeyHex string `json:"internal_key_hex"`
	ValueHex       string `json:"value_hex"`
}

type frozenTrace struct {
	Name    string             `json:"name"`
	Writes  []frozenTraceWrite `json:"writes"`
	Entries []frozenTraceEntry `json:"entries"`
}

type expectedRunEntry struct {
	internalKey []byte
	value       []byte
}

func TestPortableFrozenRunTrace(t *testing.T) {
	var fixture frozenTrace
	if err := json.Unmarshal(frozenRunTrace, &fixture); err != nil {
		t.Fatal(err)
	}
	memtable := New()
	for index, write := range fixture.Writes {
		key, err := hex.DecodeString(write.KeyHex)
		if err != nil {
			t.Fatal(err)
		}
		value, err := hex.DecodeString(write.ValueHex)
		if err != nil {
			t.Fatal(err)
		}
		t.Run(fixture.Name+"/"+strconv.Itoa(index), func(t *testing.T) {
			switch write.Action {
			case "put":
				if err := memtable.Put(key, value, write.Sequence); err != nil {
					t.Fatalf("Put: %v", err)
				}
			case "delete":
				if err := memtable.Delete(key, write.Sequence); err != nil {
					t.Fatalf("Delete: %v", err)
				}
			default:
				t.Fatalf("unknown write action %q", write.Action)
			}
		})
	}
	run := memtable.Freeze()
	if run.Len() != len(fixture.Entries) {
		t.Fatalf("frozen length = %d, want %d", run.Len(), len(fixture.Entries))
	}
	for index, want := range fixture.Entries {
		wantKey, err := hex.DecodeString(want.InternalKeyHex)
		if err != nil {
			t.Fatal(err)
		}
		wantValue, err := hex.DecodeString(want.ValueHex)
		if err != nil {
			t.Fatal(err)
		}
		got, found := run.EntryAt(index)
		if !found || !bytes.Equal(got.InternalKey, wantKey) || !bytes.Equal(got.Value, wantValue) {
			t.Errorf("EntryAt(%d) = {%x, %x}, %v, want {%x, %x}", index, got.InternalKey, got.Value, found, wantKey, wantValue)
		}
	}
}

func TestFreezeMatchesIndependentVersionModel(t *testing.T) {
	keys := [][]byte{{}, {0x00}, {0x00, 0xff}, {'a'}, {'a', 0x00}, {'a', 0x00, 1}, {0x80, 0xff}, {0xff}}
	sequences := []uint64{0, 1, 2, 3, 7, 15, 128, modelMaxSequence}
	for seed := range 32 {
		rng := rand.New(rand.NewSource(int64(3_500 + seed)))
		memtable := New()
		model := make([]modelEntry, 0)
		for step := range 100 {
			key := keys[rng.Intn(len(keys))]
			sequence := sequences[rng.Intn(len(sequences))]
			kind := uint8(rng.Intn(2))
			value := []byte{byte(seed), byte(step), byte(rng.Intn(256))}
			if rng.Intn(5) == 0 {
				value = []byte{}
			}
			if kind == 0 {
				if err := memtable.Delete(key, sequence); err != nil {
					t.Fatal(err)
				}
				model = modelReplace(model, key, sequence, kind, nil)
			} else {
				if err := memtable.Put(key, value, sequence); err != nil {
					t.Fatal(err)
				}
				model = modelReplace(model, key, sequence, kind, value)
			}
			if got := memtable.Len(); got != len(model) {
				t.Fatalf("seed=%d step=%d Len=%d, model has %d records", seed, step, got, len(model))
			}
			checkFrozenModel(t, memtable.Freeze(), model)
		}
	}
}

func TestFrozenRunGenerationAndEntryBytesAreDetached(t *testing.T) {
	memtable := New()
	if err := memtable.Put([]byte("a"), []byte("before"), 3); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Delete([]byte("b"), 2); err != nil {
		t.Fatal(err)
	}
	before := memtable.Freeze()
	if err := memtable.Put([]byte("a"), []byte("replacement"), 3); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Put([]byte("c"), []byte{}, 0); err != nil {
		t.Fatal(err)
	}
	after := memtable.Freeze()
	if before.Len() != 2 || after.Len() != 3 {
		t.Fatalf("frozen generations have lengths %d and %d, want 2 and 3", before.Len(), after.Len())
	}
	oldEntry, ok := before.EntryAt(0)
	if !ok {
		t.Fatal("old frozen entry missing")
	}
	oldDecoded, err := internalkey.Decode(oldEntry.InternalKey)
	if err != nil || !bytes.Equal(oldDecoded.UserKey, []byte("a")) || string(oldEntry.Value) != "before" {
		t.Fatalf("old generation changed: %+v decode=%+v err=%v", oldEntry, oldDecoded, err)
	}
	oldEntry.InternalKey[0] ^= 0xff
	oldEntry.Value[0] ^= 0xff
	oldStable, ok := before.EntryAt(0)
	if !ok || string(oldStable.Value) != "before" || !bytes.Equal(oldStable.InternalKey, modelInternalKey([]byte("a"), 3, 1)) {
		t.Fatalf("mutating old exported entry changed its run: %+v, %v", oldStable, ok)
	}
	newEntry, ok := after.EntryAt(0)
	if !ok || string(newEntry.Value) != "replacement" {
		t.Fatalf("new generation missing replacement: %+v, %v", newEntry, ok)
	}

	newEntry.InternalKey[0] ^= 0xff
	if len(newEntry.Value) > 0 {
		newEntry.Value[0] ^= 0xff
	}
	again, ok := after.EntryAt(0)
	if !ok || string(again.Value) != "replacement" || !bytes.Equal(again.InternalKey, modelInternalKey([]byte("a"), 3, 1)) {
		t.Fatalf("mutating an exported entry changed its run: %+v, %v", again, ok)
	}
	copyOfRun := after
	copyEntry, ok := copyOfRun.EntryAt(0)
	if !ok || !bytes.Equal(copyEntry.InternalKey, again.InternalKey) || !bytes.Equal(copyEntry.Value, again.Value) {
		t.Fatalf("copied immutable handle changed: %+v, %v", copyEntry, ok)
	}
	copyEntry.InternalKey[0] ^= 0xff
	copyEntry.Value[0] ^= 0xff
	stable, ok := after.EntryAt(0)
	if !ok || !bytes.Equal(stable.InternalKey, again.InternalKey) || !bytes.Equal(stable.Value, again.Value) {
		t.Fatalf("mutating copied handle entry changed source run: %+v, %v", stable, ok)
	}

	oldPoint, err := memtable.Get([]byte("a"), 3)
	if err != nil || oldPoint.Kind != ReadValue || string(oldPoint.Value) != "replacement" {
		t.Fatalf("source point read after freeze = %+v, %v", oldPoint, err)
	}
}

func TestZeroAndNilSourcesFreezeToUsableEmptyRuns(t *testing.T) {
	var zero Memtable
	var nilTable *Memtable
	for name, run := range map[string]FrozenRun{"zero": zero.Freeze(), "nil": nilTable.Freeze(), "literal": {}} {
		t.Run(name, func(t *testing.T) {
			if run.Len() != 0 {
				t.Fatalf("empty run Len=%d, want 0", run.Len())
			}
			for _, index := range []int{-1, 0} {
				if entry, found := run.EntryAt(index); found || len(entry.InternalKey) != 0 || len(entry.Value) != 0 {
					t.Fatalf("EntryAt(%d) = %+v, %v, want zero/false", index, entry, found)
				}
			}
		})
	}
}

func TestFrozenRunSupportsParallelReadersDuringSourceMutation(t *testing.T) {
	memtable := New()
	for key := range 16 {
		for sequence := range 4 {
			value := []byte{byte(key), byte(sequence)}
			if err := memtable.Put([]byte{byte(key)}, value, uint64(sequence)); err != nil {
				t.Fatal(err)
			}
		}
	}
	run := memtable.Freeze()
	want := make([]expectedRunEntry, run.Len())
	for index := range want {
		entry, found := run.EntryAt(index)
		if !found {
			t.Fatalf("fixture EntryAt(%d) missing", index)
		}
		want[index] = expectedRunEntry{internalKey: entry.InternalKey, value: entry.Value}
	}

	var readers sync.WaitGroup
	readers.Add(6)
	for worker := range 6 {
		go func(worker int) {
			defer readers.Done()
			for repeat := range 300 {
				if run.Len() != len(want) {
					t.Errorf("reader %d repeat %d saw run length %d", worker, repeat, run.Len())
					return
				}
				index := (worker + repeat) % len(want)
				entry, found := run.EntryAt(index)
				if !found || !bytes.Equal(entry.InternalKey, want[index].internalKey) || !bytes.Equal(entry.Value, want[index].value) {
					t.Errorf("reader %d repeat %d changed EntryAt(%d)", worker, repeat, index)
					return
				}
				entry.InternalKey[0] ^= 0xff
				if len(entry.Value) > 0 {
					entry.Value[0] ^= 0xff
				}
			}
		}(worker)
	}
	for sequence := range 300 {
		key := []byte{byte(sequence % 16)}
		value := []byte{0xfa, byte(sequence)}
		if err := memtable.Put(key, value, uint64(10+sequence)); err != nil {
			t.Fatal(err)
		}
		if sequence%3 == 0 {
			if err := memtable.Delete([]byte{byte((sequence + 1) % 16)}, uint64(500+sequence)); err != nil {
				t.Fatal(err)
			}
		}
	}
	readers.Wait()
	for index := range want {
		entry, found := run.EntryAt(index)
		if !found || !bytes.Equal(entry.InternalKey, want[index].internalKey) || !bytes.Equal(entry.Value, want[index].value) {
			t.Fatalf("source mutation or parallel reads changed frozen entry %d", index)
		}
	}
}

func TestFrozenRunEntryAtReturnsZeroOnEveryInvalidBound(t *testing.T) {
	memtable := New()
	if err := memtable.Put([]byte("only"), []byte("value"), 0); err != nil {
		t.Fatal(err)
	}
	run := memtable.Freeze()
	for _, index := range []int{-1, run.Len(), run.Len() + 10} {
		if entry, found := run.EntryAt(index); found || len(entry.InternalKey) != 0 || len(entry.Value) != 0 {
			t.Errorf("EntryAt(%d) = %+v, %v, want zero/false", index, entry, found)
		}
	}
}

func checkFrozenModel(t *testing.T, run FrozenRun, model []modelEntry) {
	t.Helper()
	want := make([]expectedRunEntry, len(model))
	for index, entry := range model {
		want[index] = expectedRunEntry{
			internalKey: modelInternalKey(entry.userKey, entry.seq, entry.kind),
			value:       bytes.Clone(entry.value),
		}
	}
	sort.Slice(want, func(i, j int) bool {
		left, right := want[i].internalKey, want[j].internalKey
		leftUser := left[:len(left)-modelTagBytes]
		rightUser := right[:len(right)-modelTagBytes]
		if order := bytes.Compare(leftUser, rightUser); order != 0 {
			return order < 0
		}
		leftTag := binary.LittleEndian.Uint64(left[len(left)-modelTagBytes:])
		rightTag := binary.LittleEndian.Uint64(right[len(right)-modelTagBytes:])
		return leftTag > rightTag
	})
	if run.Len() != len(want) {
		t.Fatalf("frozen length=%d, model length=%d", run.Len(), len(want))
	}
	for index := range want {
		got, found := run.EntryAt(index)
		if !found || !bytes.Equal(got.InternalKey, want[index].internalKey) || !bytes.Equal(got.Value, want[index].value) {
			t.Fatalf("EntryAt(%d)={%x,%x}/%v, want {%x,%x}", index, got.InternalKey, got.Value, found, want[index].internalKey, want[index].value)
		}
	}
}

func modelInternalKey(userKey []byte, sequence uint64, kind uint8) []byte {
	key := make([]byte, len(userKey)+modelTagBytes)
	copy(key, userKey)
	binary.LittleEndian.PutUint64(key[len(userKey):], sequence<<8|uint64(kind))
	return key
}

func FuzzFrozenRunMatchesIndependentVersionModel(f *testing.F) {
	f.Add([]byte{0, 0, 1, 'x', 1, 1, 2, 'a', 2, 2, 1, 'b', 3, 0, 0, 'x'})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, operations []byte) {
		if len(operations) > 128 {
			operations = operations[:128]
		}
		keys := [][]byte{nil, {0x00}, {'a'}, {'a', 0}, {0xff}}
		memtable := New()
		model := make([]modelEntry, 0)
		for offset := 0; offset+3 < len(operations); offset += 4 {
			key := keys[int(operations[offset])%len(keys)]
			sequence := uint64(operations[offset+1] % 8)
			kind := uint8(operations[offset+2] % 2)
			value := []byte{operations[offset+3]}
			if kind == 0 {
				if err := memtable.Delete(key, sequence); err != nil {
					t.Fatal(err)
				}
				model = modelReplace(model, key, sequence, kind, nil)
			} else {
				if err := memtable.Put(key, value, sequence); err != nil {
					t.Fatal(err)
				}
				model = modelReplace(model, key, sequence, kind, value)
			}
		}
		checkFrozenModel(t, memtable.Freeze(), model)
	})
}
