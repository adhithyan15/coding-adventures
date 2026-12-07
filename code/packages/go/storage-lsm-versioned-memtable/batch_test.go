package storagelsmversionedmemtable

import (
	"bytes"
	"errors"
	"math/rand"
	"reflect"
	"sort"
	"testing"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
)

func TestApplyBatchMatchesSequentialOperations(t *testing.T) {
	mutations := []Mutation{
		{UserKey: []byte("z"), Value: []byte("old"), Sequence: 1, Kind: internalkey.KindValue},
		{UserKey: []byte("a"), Value: []byte("ignored delete bytes"), Sequence: 2, Kind: internalkey.KindDeletion},
		{UserKey: []byte("z"), Value: []byte("new"), Sequence: 3, Kind: internalkey.KindValue},
		{UserKey: []byte("z"), Value: []byte("replacement"), Sequence: 3, Kind: internalkey.KindValue},
		{UserKey: []byte("same"), Value: []byte("value"), Sequence: 7, Kind: internalkey.KindValue},
		{UserKey: []byte("same"), Value: []byte("ignored"), Sequence: 7, Kind: internalkey.KindDeletion},
	}
	batched := New()
	if err := batched.ApplyBatch(mutations); err != nil {
		t.Fatal(err)
	}
	sequential := New()
	for _, mutation := range mutations {
		var err error
		if mutation.Kind == internalkey.KindDeletion {
			err = sequential.Delete(mutation.UserKey, mutation.Sequence)
		} else {
			err = sequential.Put(mutation.UserKey, mutation.Value, mutation.Sequence)
		}
		if err != nil {
			t.Fatal(err)
		}
	}
	if !reflect.DeepEqual(batched.Freeze(), sequential.Freeze()) {
		t.Fatalf("batch and sequential runs differ: batch=%#v sequential=%#v", batched.Freeze(), sequential.Freeze())
	}
	for _, key := range [][]byte{[]byte("a"), []byte("z"), []byte("same")} {
		for _, snapshot := range []uint64{0, 1, 2, 3, 7, internalkey.MaxSequence} {
			got, err := batched.Get(key, snapshot)
			want, wantErr := sequential.Get(key, snapshot)
			if err != nil || wantErr != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("Get(%q,%d) batch=(%+v,%v), sequential=(%+v,%v)", key, snapshot, got, err, want, wantErr)
			}
		}
	}
}

func TestApplyBatchNilAndEmptyBehavior(t *testing.T) {
	var nilTable *Memtable
	if err := nilTable.ApplyBatch(nil); err != ErrNilMemtable {
		t.Fatalf("nil receiver error = %v", err)
	}
	if err := nilTable.ApplyBatch([]Mutation{{UserKey: make([]byte, internalkey.MaxEncodedKeyBytes), Kind: 99}}); err != ErrNilMemtable {
		t.Fatalf("nil receiver inspected batch: %v", err)
	}
	var zero Memtable
	if err := zero.ApplyBatch(nil); err != nil || zero.entries != nil {
		t.Fatalf("empty nil batch err=%v configured=%t", err, zero.entries != nil)
	}
	if err := zero.ApplyBatch([]Mutation{}); err != nil || zero.entries != nil {
		t.Fatalf("empty allocated batch err=%v configured=%t", err, zero.entries != nil)
	}
	configured := New()
	before := configured.entries
	if err := configured.ApplyBatch(nil); err != nil || configured.entries != before {
		t.Fatalf("empty batch changed configured table: err=%v", err)
	}
}

func TestApplyBatchLateRefusalIsAtomicAndDoesNotConfigureZeroValue(t *testing.T) {
	oversizedKey := make([]byte, internalkey.MaxEncodedKeyBytes-internalkey.TagBytes+1)
	invalids := []struct {
		name      string
		mutation  Mutation
		wantError error
	}{
		{"key width", Mutation{UserKey: oversizedKey, Kind: internalkey.KindValue}, internalkey.ErrEncodedKeyTooLarge},
		{"kind", Mutation{UserKey: []byte("bad-kind"), Kind: 9}, internalkey.ErrUnknownKind},
		{"sequence", Mutation{UserKey: []byte("bad-sequence"), Sequence: internalkey.MaxSequence + 1, Kind: internalkey.KindValue}, internalkey.ErrSequenceOverflow},
	}
	for _, invalid := range invalids {
		t.Run(invalid.name, func(t *testing.T) {
			table := New()
			if err := table.Put([]byte("existing"), []byte("before"), 4); err != nil {
				t.Fatal(err)
			}
			before := table.Freeze()
			batch := []Mutation{
				{UserKey: []byte("new"), Value: []byte("must not appear"), Sequence: 5, Kind: internalkey.KindValue},
				{UserKey: []byte("existing"), Value: []byte("must not replace"), Sequence: 4, Kind: internalkey.KindValue},
				invalid.mutation,
			}
			if err := table.ApplyBatch(batch); err != invalid.wantError {
				t.Fatalf("ApplyBatch error=%v, want %v", err, invalid.wantError)
			}
			if !reflect.DeepEqual(table.Freeze(), before) {
				t.Fatalf("refusing batch changed frozen run: got=%#v want=%#v", table.Freeze(), before)
			}
		})
	}
	var zero Memtable
	if err := zero.ApplyBatch([]Mutation{
		{UserKey: []byte("valid"), Value: []byte("not installed"), Sequence: 1, Kind: internalkey.KindValue},
		{UserKey: []byte("bad"), Sequence: internalkey.MaxSequence + 1, Kind: internalkey.KindValue},
	}); !errors.Is(err, internalkey.ErrSequenceOverflow) {
		t.Fatalf("late invalid zero-value batch error=%v", err)
	}
	if zero.entries != nil || zero.Len() != 0 {
		t.Fatalf("refusal configured zero-value table: entries=%p len=%d", zero.entries, zero.Len())
	}
}

func TestApplyBatchDetachesInputsPreservesFrozenRunsAndDeleteIgnoresValue(t *testing.T) {
	table := New()
	if err := table.Put([]byte("prior"), []byte("stable"), 1); err != nil {
		t.Fatal(err)
	}
	prior := table.Freeze()
	key := []byte("key")
	value := []byte("stored")
	ignored := []byte("delete value")
	mutations := []Mutation{
		{UserKey: key, Value: value, Sequence: 3, Kind: internalkey.KindValue},
		{UserKey: []byte("gone"), Value: ignored, Sequence: 4, Kind: internalkey.KindDeletion},
	}
	if err := table.ApplyBatch(mutations); err != nil {
		t.Fatal(err)
	}
	key[0] = 'X'
	value[0] = 'X'
	ignored[0] = 'X'
	got, err := table.Get([]byte("key"), 3)
	if err != nil || got.Kind != ReadValue || !bytes.Equal(got.Value, []byte("stored")) {
		t.Fatalf("stored mutation aliases input: %+v, %v", got, err)
	}
	deleted, err := table.Get([]byte("gone"), 4)
	if err != nil || deleted.Kind != ReadDeleted || deleted.Value != nil {
		t.Fatalf("Delete retained caller Value: %+v, %v", deleted, err)
	}
	if prior.Len() != 1 {
		t.Fatalf("earlier frozen run changed length: %d", prior.Len())
	}
	entry, ok := prior.EntryAt(0)
	if !ok {
		t.Fatal("prior frozen entry disappeared")
	}
	decoded, err := internalkey.Decode(entry.InternalKey)
	if err != nil || string(decoded.UserKey) != "prior" || string(entry.Value) != "stable" {
		t.Fatalf("prior frozen run changed: %+v, %v", entry, err)
	}
}

func TestPrepareBatchDetachesInputsAndCanBeInstalledMoreThanOnce(t *testing.T) {
	key := []byte("key")
	value := []byte("prepared")
	ignored := []byte("ignored deletion value")
	mutations := []Mutation{
		{UserKey: key, Value: value, Sequence: 7, Kind: internalkey.KindValue},
		{UserKey: []byte("gone"), Value: ignored, Sequence: 8, Kind: internalkey.KindDeletion},
		{UserKey: []byte("key"), Value: []byte("replacement"), Sequence: 7, Kind: internalkey.KindValue},
	}
	prepared, err := PrepareBatch(mutations)
	if err != nil {
		t.Fatal(err)
	}
	key[0] = 'X'
	value[0] = 'X'
	ignored[0] = 'X'
	mutations[2].Value[0] = 'X'

	first, second := new(Memtable), new(Memtable)
	copyOfPrepared := prepared
	for _, target := range []*Memtable{first, second} {
		if err := target.InstallPrepared(prepared); err != nil {
			t.Fatal(err)
		}
	}
	if err := first.InstallPrepared(copyOfPrepared); err != nil {
		t.Fatal(err)
	}
	for _, target := range []*Memtable{first, second} {
		got, err := target.Get([]byte("key"), 7)
		if err != nil || got.Kind != ReadValue || !bytes.Equal(got.Value, []byte("replacement")) {
			t.Fatalf("prepared value was not detached or ordered: %+v, %v", got, err)
		}
		deleted, err := target.Get([]byte("gone"), 8)
		if err != nil || deleted.Kind != ReadDeleted || deleted.Value != nil {
			t.Fatalf("prepared deletion retained a payload: %+v, %v", deleted, err)
		}
		run := target.Freeze()
		for index := 0; index < run.Len(); index++ {
			entry, ok := run.EntryAt(index)
			if !ok {
				t.Fatalf("prepared entry %d disappeared", index)
			}
			decoded, err := internalkey.Decode(entry.InternalKey)
			if err != nil {
				t.Fatal(err)
			}
			if decoded.Kind == internalkey.KindDeletion && entry.Value != nil {
				t.Fatalf("prepared deletion retained payload %q", entry.Value)
			}
		}
	}
	if err := first.Put([]byte("independent"), []byte("first only"), 9); err != nil {
		t.Fatal(err)
	}
	got, err := second.Get([]byte("independent"), 9)
	if err != nil || got.Kind != ReadMissing {
		t.Fatalf("installing the same prepared value coupled tables: %+v, %v", got, err)
	}
}

func TestPrepareBatchLateRefusalIsAtomicAndEmptyInstallationIsANoop(t *testing.T) {
	table := New()
	if err := table.Put([]byte("existing"), []byte("stable"), 4); err != nil {
		t.Fatal(err)
	}
	before := table.Freeze()
	mutations := []Mutation{
		{UserKey: []byte("new"), Value: []byte("not installed"), Sequence: 5, Kind: internalkey.KindValue},
		{UserKey: []byte("bad"), Sequence: 1, Kind: 9},
	}
	prepared, err := PrepareBatch(mutations)
	if err != internalkey.ErrUnknownKind {
		t.Fatalf("late preparation error=%v", err)
	}
	if !reflect.DeepEqual(prepared, PreparedBatch{}) {
		t.Fatalf("failed preparation exposed a partial value: %#v", prepared)
	}
	if !reflect.DeepEqual(table.Freeze(), before) {
		t.Fatalf("preparation changed a table: got=%#v want=%#v", table.Freeze(), before)
	}
	var zero Memtable
	if err := zero.InstallPrepared(PreparedBatch{}); err != nil || zero.entries != nil {
		t.Fatalf("empty install changed zero table: err=%v entries=%p", err, zero.entries)
	}
	if err := table.InstallPrepared(PreparedBatch{}); err != nil || !reflect.DeepEqual(table.Freeze(), before) {
		t.Fatalf("empty install changed configured table: err=%v", err)
	}
	var nilTable *Memtable
	if err := nilTable.InstallPrepared(PreparedBatch{}); err != ErrNilMemtable {
		t.Fatalf("nil install error=%v", err)
	}
}

func FuzzApplyBatchMatchesSequentialModel(f *testing.F) {
	f.Add([]byte{0, 1, 0, 1, 2, 3, 1, 0})
	f.Add([]byte{1, 9, 2, 2, 0, 4, 3, 7})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 256 {
			t.Skip()
		}
		mutations := make([]Mutation, 0, len(input)/4)
		for index := 0; index+3 < len(input); index += 4 {
			kind := internalkey.Kind(input[index+3] % 3)
			sequence := uint64(input[index+2])
			if input[index+2]&0x80 != 0 {
				sequence = internalkey.MaxSequence + 1
			}
			mutations = append(mutations, Mutation{
				UserKey:  []byte{input[index]},
				Value:    []byte{input[index+1]},
				Sequence: sequence,
				Kind:     kind,
			})
		}

		batchTable := New()
		sequentialTable := New()
		for _, table := range []*Memtable{batchTable, sequentialTable} {
			if err := table.Put([]byte("seed"), []byte("base"), 2); err != nil {
				t.Fatal(err)
			}
		}
		before := batchTable.Freeze()
		var firstErr error
		for _, mutation := range mutations {
			if _, err := internalkey.Encode(mutation.UserKey, mutation.Sequence, mutation.Kind); err != nil {
				firstErr = err
				break
			}
		}
		batchErr := batchTable.ApplyBatch(mutations)
		if firstErr != nil {
			_, prepareErr := PrepareBatch(mutations)
			if batchErr != firstErr || prepareErr != firstErr || !reflect.DeepEqual(batchTable.Freeze(), before) {
				t.Fatalf("refusal apply=%v prepare=%v, want %v; table changed=%t", batchErr, prepareErr, firstErr, !reflect.DeepEqual(batchTable.Freeze(), before))
			}
			return
		}
		if batchErr != nil {
			t.Fatal(batchErr)
		}
		preparedTable := New()
		if err := preparedTable.Put([]byte("seed"), []byte("base"), 2); err != nil {
			t.Fatal(err)
		}
		prepared, err := PrepareBatch(mutations)
		if err != nil {
			t.Fatal(err)
		}
		if err := preparedTable.InstallPrepared(prepared); err != nil {
			t.Fatal(err)
		}
		for _, mutation := range mutations {
			var err error
			if mutation.Kind == internalkey.KindDeletion {
				err = sequentialTable.Delete(mutation.UserKey, mutation.Sequence)
			} else {
				err = sequentialTable.Put(mutation.UserKey, mutation.Value, mutation.Sequence)
			}
			if err != nil {
				t.Fatal(err)
			}
		}
		if !reflect.DeepEqual(batchTable.Freeze(), sequentialTable.Freeze()) {
			t.Fatalf("batch differs from sequential model: %x", input)
		}
		if !reflect.DeepEqual(preparedTable.Freeze(), sequentialTable.Freeze()) {
			t.Fatalf("prepared batch differs from sequential model: %x", input)
		}
	})
}

func TestApplyBatchIndependentDeterministicModel(t *testing.T) {
	random := rand.New(rand.NewSource(0x22_22))
	for history := 0; history < 500; history++ {
		mutations := make([]Mutation, 1+random.Intn(24))
		for index := range mutations {
			kind := internalkey.Kind(random.Intn(2))
			mutations[index] = Mutation{
				UserKey:  []byte{byte(random.Intn(8)), byte(random.Intn(4))},
				Value:    []byte{byte(random.Intn(256))},
				Sequence: uint64(random.Intn(20)),
				Kind:     kind,
			}
		}
		batched := New()
		if err := batched.ApplyBatch(mutations); err != nil {
			t.Fatal(err)
		}
		prepared, err := PrepareBatch(mutations)
		if err != nil {
			t.Fatal(err)
		}
		preparedTable := New()
		if err := preparedTable.InstallPrepared(prepared); err != nil {
			t.Fatal(err)
		}
		expected := make(map[string][]byte)
		for _, mutation := range mutations {
			encoded, err := internalkey.Encode(mutation.UserKey, mutation.Sequence, mutation.Kind)
			if err != nil {
				t.Fatal(err)
			}
			if mutation.Kind == internalkey.KindValue {
				expected[string(encoded)] = bytes.Clone(mutation.Value)
			} else {
				expected[string(encoded)] = nil
			}
		}
		keys := make([][]byte, 0, len(expected))
		for key := range expected {
			keys = append(keys, []byte(key))
		}
		sort.Slice(keys, func(left, right int) bool {
			order, err := internalkey.Compare(keys[left], keys[right])
			if err != nil {
				t.Fatal(err)
			}
			return order < 0
		})
		frozen := batched.Freeze()
		if !reflect.DeepEqual(frozen, preparedTable.Freeze()) {
			t.Fatalf("history %d prepared and direct batch differ", history)
		}
		if frozen.Len() != len(keys) {
			t.Fatalf("history %d length=%d, model=%d", history, frozen.Len(), len(keys))
		}
		for index, key := range keys {
			entry, ok := frozen.EntryAt(index)
			if !ok || !bytes.Equal(entry.InternalKey, key) || !bytes.Equal(entry.Value, expected[string(key)]) {
				t.Fatalf("history %d entry %d=%+v, want key=%x value=%x", history, index, entry, key, expected[string(key)])
			}
		}
	}
}
