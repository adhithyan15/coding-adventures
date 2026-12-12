package storagelsmversionedmemtable

import (
	"bytes"
	_ "embed"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math/rand"
	"reflect"
	"strconv"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/skip-list"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
)

//go:embed testdata/memtable_trace.json
var embeddedTrace []byte

type traceOperation struct {
	Action       string  `json:"action"`
	KeyHex       string  `json:"key_hex"`
	ValueHex     string  `json:"value_hex,omitempty"`
	Sequence     uint64  `json:"sequence,string,omitempty"`
	Snapshot     uint64  `json:"snapshot,string,omitempty"`
	WantKind     string  `json:"want_kind,omitempty"`
	WantSequence uint64  `json:"want_sequence,string,omitempty"`
	WantValueHex *string `json:"want_value_hex,omitempty"`
	WantLength   int     `json:"want_length"`
}

type traceFixture struct {
	Name       string           `json:"name"`
	Operations []traceOperation `json:"operations"`
}

func TestPortableMemtablePointOperationTrace(t *testing.T) {
	var fixture traceFixture
	if err := json.Unmarshal(embeddedTrace, &fixture); err != nil {
		t.Fatal(err)
	}
	memtable := New()
	for index, operation := range fixture.Operations {
		key, err := hex.DecodeString(operation.KeyHex)
		if err != nil {
			t.Fatal(err)
		}
		value, err := hex.DecodeString(operation.ValueHex)
		if err != nil {
			t.Fatal(err)
		}
		t.Run(fixture.Name+"/"+strconv.Itoa(index), func(t *testing.T) {
			switch operation.Action {
			case "put":
				if err := memtable.Put(key, value, operation.Sequence); err != nil {
					t.Fatalf("Put: %v", err)
				}
			case "delete":
				if err := memtable.Delete(key, operation.Sequence); err != nil {
					t.Fatalf("Delete: %v", err)
				}
			case "get":
				got, err := memtable.Get(key, operation.Snapshot)
				if err != nil {
					t.Fatalf("Get: %v", err)
				}
				if gotKind := readKindName(got.Kind); gotKind != operation.WantKind {
					t.Fatalf("Get kind = %s, want %s", gotKind, operation.WantKind)
				}
				if got.Kind != ReadMissing && got.Sequence != operation.WantSequence {
					t.Fatalf("Get sequence = %d, want %d", got.Sequence, operation.WantSequence)
				}
				if operation.WantValueHex != nil {
					wantValue, err := hex.DecodeString(*operation.WantValueHex)
					if err != nil {
						t.Fatal(err)
					}
					if !bytes.Equal(got.Value, wantValue) {
						t.Fatalf("Get value = %x, want %x", got.Value, wantValue)
					}
				} else if got.Value != nil {
					t.Fatalf("non-value result carried bytes %x", got.Value)
				}
			default:
				t.Fatalf("unknown trace action %q", operation.Action)
			}
			if got := memtable.Len(); got != operation.WantLength {
				t.Fatalf("Len = %d, want %d", got, operation.WantLength)
			}
		})
	}
}

func TestSnapshotReadsReplacementDeletionAndKindOrder(t *testing.T) {
	memtable := New()
	key := []byte("item")
	if err := memtable.Put(key, []byte("old"), 1); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Delete(key, 2); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Put(key, []byte("new"), 4); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Put(key, []byte("replacement"), 4); err != nil {
		t.Fatal(err)
	}
	if got := memtable.Len(); got != 3 {
		t.Fatalf("Len after comparator-equal replacement = %d, want 3", got)
	}
	for _, test := range []struct {
		snapshot uint64
		kind     ReadKind
		sequence uint64
		value    []byte
	}{
		{snapshot: 0, kind: ReadMissing},
		{snapshot: 1, kind: ReadValue, sequence: 1, value: []byte("old")},
		{snapshot: 2, kind: ReadDeleted, sequence: 2},
		{snapshot: 3, kind: ReadDeleted, sequence: 2},
		{snapshot: 4, kind: ReadValue, sequence: 4, value: []byte("replacement")},
		{snapshot: internalkey.MaxSequence, kind: ReadValue, sequence: 4, value: []byte("replacement")},
	} {
		got, err := memtable.Get(key, test.snapshot)
		if err != nil || got.Kind != test.kind || got.Sequence != test.sequence || !bytes.Equal(got.Value, test.value) {
			t.Errorf("Get(snapshot=%d) = %+v, %v, want kind=%s seq=%d value=%q", test.snapshot, got, err, readKindName(test.kind), test.sequence, test.value)
		}
	}

	// At one sequence the value-kind tag sorts before the deletion tag, so a
	// same-sequence value is the visible entry even if deletion was inserted first.
	if err := memtable.Delete([]byte("same"), 7); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Put([]byte("same"), []byte("same-sequence"), 7); err != nil {
		t.Fatal(err)
	}
	got, err := memtable.Get([]byte("same"), 7)
	if err != nil || got.Kind != ReadValue || got.Sequence != 7 || string(got.Value) != "same-sequence" {
		t.Fatalf("same-sequence lookup = %+v, %v", got, err)
	}
}

func TestNilWritesValidateThenReturnTypedReceiverError(t *testing.T) {
	var memtable *Memtable
	if err := memtable.Put([]byte("key"), []byte("value"), 0); !errors.Is(err, ErrNilMemtable) {
		t.Fatalf("nil Put error = %v, want %v", err, ErrNilMemtable)
	}
	if err := memtable.Delete([]byte("key"), 0); !errors.Is(err, ErrNilMemtable) {
		t.Fatalf("nil Delete error = %v, want %v", err, ErrNilMemtable)
	}
	if err := memtable.Put([]byte("key"), []byte("value"), internalkey.MaxSequence+1); !errors.Is(err, internalkey.ErrSequenceOverflow) {
		t.Fatalf("invalid nil Put error = %v, want validation error first", err)
	}
	if err := memtable.Delete([]byte("key"), internalkey.MaxSequence+1); !errors.Is(err, internalkey.ErrSequenceOverflow) {
		t.Fatalf("invalid nil Delete error = %v, want validation error first", err)
	}
	missing, err := memtable.Get([]byte("key"), 0)
	if err != nil || missing.Kind != ReadMissing {
		t.Fatalf("nil Get = %+v, %v, want missing", missing, err)
	}
	invalid, err := memtable.Get([]byte("key"), internalkey.MaxSequence+1)
	if !errors.Is(err, internalkey.ErrSequenceOverflow) || !reflect.DeepEqual(invalid, ReadResult{}) {
		t.Fatalf("invalid nil Get = %+v, %v, want zero and validation error", invalid, err)
	}
	if got := memtable.Len(); got != 0 {
		t.Fatalf("nil Len = %d, want 0", got)
	}
}

func TestZeroValueIsReadyAndCopiesAfterUseShareState(t *testing.T) {
	var zero Memtable
	if got := zero.Len(); got != 0 {
		t.Fatalf("zero-value Len = %d, want 0", got)
	}
	missing, err := zero.Get([]byte("before"), 0)
	if err != nil || missing.Kind != ReadMissing {
		t.Fatalf("zero-value Get = %+v, %v", missing, err)
	}
	if err := zero.Put([]byte("a"), []byte("one"), 1); err != nil {
		t.Fatal(err)
	}
	if err := zero.Delete([]byte("tomb"), 0); err != nil {
		t.Fatal(err)
	}
	copyAfterUse := zero
	if err := copyAfterUse.Put([]byte("b"), []byte("two"), 1); err != nil {
		t.Fatal(err)
	}
	for _, key := range [][]byte{[]byte("a"), []byte("b")} {
		got, err := zero.Get(key, 1)
		if err != nil || got.Kind != ReadValue {
			t.Fatalf("copied table mutation missing at %q: %+v, %v", key, got, err)
		}
	}
	deleted, err := zero.Get([]byte("tomb"), 0)
	if err != nil || deleted.Kind != ReadDeleted || deleted.Sequence != 0 {
		t.Fatalf("zero-value deletion marker = %+v, %v", deleted, err)
	}
}

func TestMalformedStoredKeyReturnsZeroAndLowerCodecError(t *testing.T) {
	memtable := &Memtable{entries: skiplist.New(func(_, _ record) bool { return false })}
	memtable.entries.Insert(record{internalKey: []byte{1}})
	got, err := memtable.Get([]byte("valid query"), 0)
	if !errors.Is(err, internalkey.ErrInvalidKeyWidth) || !reflect.DeepEqual(got, ReadResult{}) {
		t.Fatalf("corrupt stored record Get = %+v, %v, want zero and invalid-width error", got, err)
	}
}

func TestInternalComparatorRejectsImpossibleCorruptStoredKey(t *testing.T) {
	memtable := New()
	memtable.entries.Insert(record{internalKey: []byte{1}})
	deferred := false
	func() {
		defer func() { deferred = recover() != nil }()
		_ = memtable.Put([]byte("valid"), []byte("value"), 1)
	}()
	if !deferred {
		t.Fatal("comparison of invalid package-private key did not fail the invariant")
	}
}

func TestEmptyPrefixAndArbitraryBinaryKeys(t *testing.T) {
	memtable := New()
	keys := [][]byte{{}, {0x00}, {0x00, 0xff}, {'a'}, {'a', 0x00}, {0xff, 0x00}}
	for sequence, key := range keys {
		if err := memtable.Put(key, []byte{byte(sequence), 0xff}, uint64(sequence)); err != nil {
			t.Fatalf("Put(%x): %v", key, err)
		}
	}
	for sequence, key := range keys {
		got, err := memtable.Get(key, internalkey.MaxSequence)
		if err != nil || got.Kind != ReadValue || got.Sequence != uint64(sequence) || !bytes.Equal(got.Value, []byte{byte(sequence), 0xff}) {
			t.Fatalf("Get(%x) = %+v, %v", key, got, err)
		}
	}
	for _, missing := range [][]byte{{'a', 0x00, 0x00}, {0x80}} {
		got, err := memtable.Get(missing, internalkey.MaxSequence)
		if err != nil || got.Kind != ReadMissing || got.Value != nil {
			t.Fatalf("Get(missing %x) = %+v, %v", missing, got, err)
		}
	}
}

func TestInputAndReturnedValueBytesAreDetached(t *testing.T) {
	memtable := New()
	key := []byte{0x00, 0x80, 0xff}
	value := []byte{0x10, 0x20}
	if err := memtable.Put(key, value, 5); err != nil {
		t.Fatal(err)
	}
	key[0], value[0] = 0xff, 0xee
	got, err := memtable.Get([]byte{0x00, 0x80, 0xff}, 5)
	if err != nil || got.Kind != ReadValue || !bytes.Equal(got.Value, []byte{0x10, 0x20}) {
		t.Fatalf("stored input was not detached: %+v, %v", got, err)
	}
	got.Value[0] = 0xaa
	again, err := memtable.Get([]byte{0x00, 0x80, 0xff}, 5)
	if err != nil || !bytes.Equal(again.Value, []byte{0x10, 0x20}) {
		t.Fatalf("returned value aliased storage: %+v, %v", again, err)
	}
}

func TestPresentEmptyValueDiffersFromMissingAndDeleted(t *testing.T) {
	memtable := New()
	if err := memtable.Put([]byte("empty"), []byte{}, 0); err != nil {
		t.Fatal(err)
	}
	if err := memtable.Delete([]byte("deleted"), 0); err != nil {
		t.Fatal(err)
	}
	value, err := memtable.Get([]byte("empty"), 0)
	if err != nil || value.Kind != ReadValue || value.Sequence != 0 || len(value.Value) != 0 {
		t.Fatalf("present empty value = %+v, %v", value, err)
	}
	deleted, err := memtable.Get([]byte("deleted"), 0)
	if err != nil || deleted.Kind != ReadDeleted || deleted.Sequence != 0 || deleted.Value != nil {
		t.Fatalf("deletion marker = %+v, %v", deleted, err)
	}
	missing, err := memtable.Get([]byte("missing"), 0)
	if err != nil || missing.Kind != ReadMissing || missing.Sequence != 0 || missing.Value != nil {
		t.Fatalf("missing key = %+v, %v", missing, err)
	}
}

func TestInvalidSequenceAndKeyWidthRefuseBeforeEditingOrSeeking(t *testing.T) {
	memtable := New()
	if err := memtable.Put([]byte("safe"), []byte("value"), 1); err != nil {
		t.Fatal(err)
	}
	before := memtable.Len()
	oversized := make([]byte, internalkey.MaxEncodedKeyBytes-internalkey.TagBytes+1)
	for _, test := range []struct {
		name string
		run  func() error
		want error
	}{
		{name: "put sequence", run: func() error { return memtable.Put([]byte("x"), []byte("bad"), internalkey.MaxSequence+1) }, want: internalkey.ErrSequenceOverflow},
		{name: "put width", run: func() error { return memtable.Put(oversized, []byte("bad"), 0) }, want: internalkey.ErrEncodedKeyTooLarge},
		{name: "delete sequence", run: func() error { return memtable.Delete([]byte("x"), internalkey.MaxSequence+1) }, want: internalkey.ErrSequenceOverflow},
		{name: "delete width", run: func() error { return memtable.Delete(oversized, 0) }, want: internalkey.ErrEncodedKeyTooLarge},
	} {
		t.Run(test.name, func(t *testing.T) {
			if err := test.run(); !errors.Is(err, test.want) {
				t.Fatalf("error = %v, want %v", err, test.want)
			}
			if memtable.Len() != before {
				t.Fatalf("invalid write changed length to %d", memtable.Len())
			}
		})
	}
	for _, test := range []struct {
		name string
		key  []byte
		seq  uint64
		want error
	}{
		{name: "get sequence", key: []byte("safe"), seq: internalkey.MaxSequence + 1, want: internalkey.ErrSequenceOverflow},
		{name: "get width", key: oversized, seq: 0, want: internalkey.ErrEncodedKeyTooLarge},
	} {
		t.Run(test.name, func(t *testing.T) {
			result, err := memtable.Get(test.key, test.seq)
			if !errors.Is(err, test.want) || !reflect.DeepEqual(result, ReadResult{}) {
				t.Fatalf("Get = %+v, %v, want zero and %v", result, err, test.want)
			}
		})
	}
	got, err := memtable.Get([]byte("safe"), 1)
	if err != nil || got.Kind != ReadValue || string(got.Value) != "value" {
		t.Fatalf("valid entry changed after refusal: %+v, %v", got, err)
	}
}

func TestMaximumUserKeyWidthAndSequenceZero(t *testing.T) {
	memtable := New()
	key := bytes.Repeat([]byte{0xa5}, internalkey.MaxEncodedKeyBytes-internalkey.TagBytes)
	if err := memtable.Put(key, []byte("boundary"), 0); err != nil {
		t.Fatalf("Put at exact key width: %v", err)
	}
	got, err := memtable.Get(key, 0)
	if err != nil || got.Kind != ReadValue || got.Sequence != 0 || string(got.Value) != "boundary" {
		t.Fatalf("boundary Get = kind=%s seq=%d value=%q err=%v", readKindName(got.Kind), got.Sequence, got.Value, err)
	}
}

type modelEntry struct {
	userKey []byte
	seq     uint64
	kind    uint8
	value   []byte
}

func TestSnapshotsMatchIndependentVersionMap(t *testing.T) {
	keys := [][]byte{nil, {0x00}, {0x00, 0xff}, {'a'}, {'a', 0x00}, {'a', 0x00, 1}, {0x80, 0xff}, {0xff}}
	snapshots := []uint64{0, 1, 2, 3, 7, 15, 128, internalkey.MaxSequence}
	for seed := range 32 {
		rng := rand.New(rand.NewSource(int64(100_003 + seed)))
		memtable := New()
		model := make([]modelEntry, 0)
		for step := range 120 {
			key := keys[rng.Intn(len(keys))]
			sequence := []uint64{0, 1, 2, 3, 7, 15, 128, internalkey.MaxSequence}[rng.Intn(8)]
			kind := uint8(rng.Intn(2))
			value := []byte{byte(seed), byte(step), byte(rng.Intn(256))}
			if rng.Intn(5) == 0 {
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
			for _, lookupKey := range keys {
				for _, snapshot := range snapshots {
					want := modelGet(model, lookupKey, snapshot)
					got, err := memtable.Get(lookupKey, snapshot)
					if err != nil || got.Kind != want.Kind || got.Sequence != want.Sequence || !bytes.Equal(got.Value, want.Value) {
						t.Fatalf("seed=%d step=%d key=%x snapshot=%d got=%+v err=%v want=%+v", seed, step, lookupKey, snapshot, got, err, want)
					}
				}
			}
		}
	}
}

func modelReplace(entries []modelEntry, key []byte, sequence uint64, kind uint8, value []byte) []modelEntry {
	for index := range entries {
		if bytes.Equal(entries[index].userKey, key) && entries[index].seq == sequence && entries[index].kind == kind {
			entries[index].value = bytes.Clone(value)
			return entries
		}
	}
	return append(entries, modelEntry{userKey: bytes.Clone(key), seq: sequence, kind: kind, value: bytes.Clone(value)})
}

func modelGet(entries []modelEntry, key []byte, snapshot uint64) ReadResult {
	var selected *modelEntry
	for index := range entries {
		candidate := &entries[index]
		if !bytes.Equal(candidate.userKey, key) || candidate.seq > snapshot {
			continue
		}
		if selected == nil || candidate.seq > selected.seq || candidate.seq == selected.seq && candidate.kind > selected.kind {
			selected = candidate
		}
	}
	if selected == nil {
		return ReadResult{Kind: ReadMissing}
	}
	if selected.kind == 0 {
		return ReadResult{Kind: ReadDeleted, Sequence: selected.seq}
	}
	return ReadResult{Kind: ReadValue, Sequence: selected.seq, Value: bytes.Clone(selected.value)}
}

func readKindName(kind ReadKind) string {
	switch kind {
	case ReadMissing:
		return "missing"
	case ReadValue:
		return "value"
	case ReadDeleted:
		return "deleted"
	default:
		return "unknown"
	}
}

func FuzzMemtableSnapshotMatchesVersionMap(f *testing.F) {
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
			} else if err := memtable.Put(key, value, sequence); err != nil {
				t.Fatal(err)
			}
			model = modelReplace(model, key, sequence, kind, value)
			for _, probe := range keys {
				for _, snapshot := range []uint64{sequence, internalkey.MaxSequence} {
					got, err := memtable.Get(probe, snapshot)
					want := modelGet(model, probe, snapshot)
					if err != nil || got.Kind != want.Kind || got.Sequence != want.Sequence || !bytes.Equal(got.Value, want.Value) {
						t.Fatalf("key=%x snapshot=%d got=%+v err=%v want=%+v", probe, snapshot, got, err, want)
					}
				}
			}
		}
	})
}
