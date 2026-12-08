package storagelsmmergefrozenruns

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"os"
	"sort"
	"strconv"
	"testing"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

type inputEntry struct {
	user     []byte
	sequence uint64
	kind     internalkey.Kind
	value    []byte
}

func makeRun(t *testing.T, entries []inputEntry) memtable.FrozenRun {
	t.Helper()
	store := memtable.New()
	for _, entry := range entries {
		var err error
		if entry.kind == internalkey.KindDeletion {
			err = store.Delete(entry.user, entry.sequence)
		} else {
			err = store.Put(entry.user, entry.value, entry.sequence)
		}
		if err != nil {
			t.Fatal(err)
		}
	}
	return store.Freeze()
}

func collect(cursor *Cursor) []memtable.Entry {
	var entries []memtable.Entry
	for {
		entry, ok := cursor.Next()
		if !ok {
			return entries
		}
		entries = append(entries, entry)
	}
}

func TestPortableDecimalSequenceFixtureAndTiePrecedence(t *testing.T) {
	data, err := os.ReadFile("testdata/merge_vectors.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		Runs [][]struct {
			User     string `json:"user"`
			Sequence string `json:"sequence"`
			Kind     string `json:"kind"`
			Value    string `json:"value"`
		} `json:"runs"`
	}
	if err := json.Unmarshal(data, &fixture); err != nil {
		t.Fatal(err)
	}
	runs := make([]memtable.FrozenRun, len(fixture.Runs))
	for runIndex, fixtureRun := range fixture.Runs {
		entries := make([]inputEntry, len(fixtureRun))
		for index, item := range fixtureRun {
			user, err := hex.DecodeString(item.User)
			if err != nil {
				t.Fatal(err)
			}
			value, err := hex.DecodeString(item.Value)
			if err != nil {
				t.Fatal(err)
			}
			sequence, err := strconv.ParseUint(item.Sequence, 10, 64)
			if err != nil {
				t.Fatal(err)
			}
			kind := internalkey.KindValue
			if item.Kind == "deletion" {
				kind = internalkey.KindDeletion
			}
			entries[index] = inputEntry{user: user, sequence: sequence, kind: kind, value: value}
		}
		runs[runIndex] = makeRun(t, entries)
	}
	got, err := NewCursor(runs)
	if err != nil {
		t.Fatal(err)
	}
	entries := collect(got)
	if len(entries) != 5 {
		t.Fatalf("merged count=%d, want 5 after one duplicate is suppressed", len(entries))
	}
	if string(entries[0].Value) != "new-max" {
		t.Fatalf("exact duplicate selected %q, want newest listed run", entries[0].Value)
	}
	if entries[1].InternalKey[0] != 'a' || string(entries[1].Value) != "v9" {
		t.Fatalf("same-sequence value/deletion order not canonical: %#v", entries[:2])
	}
	if entries[3].InternalKey[0] != 'b' || len(entries[3].Value) != 0 {
		t.Fatalf("empty value was not preserved: %#v", entries[3])
	}
	last, err := internalkey.Decode(entries[4].InternalKey)
	if err != nil || last.Kind != internalkey.KindDeletion || !bytes.Equal(last.UserKey, []byte("b")) {
		t.Fatalf("deletion marker was not retained: %#v err=%v", last, err)
	}
}

func TestMergeMatchesIndependentlySortedUnion(t *testing.T) {
	inputs := [][]inputEntry{
		{
			{user: []byte("k"), sequence: 11, kind: internalkey.KindValue, value: []byte("new")},
			{user: []byte("a"), sequence: 2, kind: internalkey.KindValue, value: []byte("a2")},
			{user: []byte("k"), sequence: 7, kind: internalkey.KindDeletion},
		},
		{
			{user: []byte("k"), sequence: 11, kind: internalkey.KindValue, value: []byte("old")},
			{user: []byte("k"), sequence: 9, kind: internalkey.KindValue, value: []byte("k9")},
			{user: []byte("a"), sequence: 2, kind: internalkey.KindDeletion},
		},
		{
			{user: []byte("z"), sequence: internalkey.MaxSequence, kind: internalkey.KindValue, value: []byte("max")},
			{user: []byte("k"), sequence: 7, kind: internalkey.KindValue, value: []byte("k7")},
		},
	}
	runs := make([]memtable.FrozenRun, len(inputs))
	for index := range inputs {
		runs[index] = makeRun(t, inputs[index])
	}
	want := referenceMerge(runs)
	cursor, err := NewCursor(runs)
	if err != nil {
		t.Fatal(err)
	}
	got := collect(cursor)
	if !entriesEqual(got, want) {
		t.Fatalf("merge mismatch\ngot:  %#v\nwant: %#v", got, want)
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("exhausted cursor yielded an entry")
	}
}

func TestRunOrderControlsExactDuplicateWinner(t *testing.T) {
	newer := makeRun(t, []inputEntry{{user: []byte("same"), sequence: 12, kind: internalkey.KindValue, value: []byte("new")}})
	older := makeRun(t, []inputEntry{{user: []byte("same"), sequence: 12, kind: internalkey.KindValue, value: []byte("old")}})
	for _, test := range []struct {
		name string
		runs []memtable.FrozenRun
		want string
	}{
		{"newest first", []memtable.FrozenRun{newer, older}, "new"},
		{"old run listed first", []memtable.FrozenRun{older, newer}, "old"},
	} {
		t.Run(test.name, func(t *testing.T) {
			cursor, err := NewCursor(test.runs)
			if err != nil {
				t.Fatal(err)
			}
			entry, ok := cursor.Next()
			if !ok || string(entry.Value) != test.want {
				t.Fatalf("winner=%q,%v, want %q", entry.Value, ok, test.want)
			}
			if _, ok := cursor.Next(); ok {
				t.Fatal("exact duplicate was yielded twice")
			}
		})
	}
}

func referenceMerge(runs []memtable.FrozenRun) []memtable.Entry {
	var all []memtable.Entry
	for _, run := range runs {
		for index := 0; index < run.Len(); index++ {
			entry, _ := run.EntryAt(index)
			all = append(all, entry)
		}
	}
	sort.SliceStable(all, func(left, right int) bool {
		return independentCompare(all[left].InternalKey, all[right].InternalKey) < 0
	})
	result := make([]memtable.Entry, 0, len(all))
	for _, entry := range all {
		if len(result) > 0 && bytes.Equal(result[len(result)-1].InternalKey, entry.InternalKey) {
			continue
		}
		result = append(result, entry)
	}
	return result
}

func independentCompare(left, right []byte) int {
	leftKey, _ := internalkey.Decode(left)
	rightKey, _ := internalkey.Decode(right)
	if order := bytes.Compare(leftKey.UserKey, rightKey.UserKey); order != 0 {
		return order
	}
	leftTag := leftKey.Sequence<<8 | uint64(leftKey.Kind)
	rightTag := rightKey.Sequence<<8 | uint64(rightKey.Kind)
	if leftTag > rightTag {
		return -1
	}
	if leftTag < rightTag {
		return 1
	}
	return 0
}

func TestMergeEmptyLimitsRunSliceAndDetachment(t *testing.T) {
	for _, runs := range [][]memtable.FrozenRun{nil, {}, {memtable.FrozenRun{}, memtable.FrozenRun{}}} {
		cursor, err := NewCursor(runs)
		if err != nil {
			t.Fatal(err)
		}
		if entries := collect(cursor); entries != nil {
			t.Fatalf("empty runs returned %#v", entries)
		}
	}
	if entry, ok := ((*Cursor)(nil)).Next(); ok || entry.InternalKey != nil || entry.Value != nil {
		t.Fatalf("nil cursor returned %#v, %v", entry, ok)
	}
	zeroCursor := Cursor{}
	if entry, ok := zeroCursor.Next(); ok || entry.InternalKey != nil || entry.Value != nil {
		t.Fatalf("zero cursor returned %#v, %v", entry, ok)
	}
	if cursor, err := NewCursor(make([]memtable.FrozenRun, MaxRuns+1)); cursor != nil || err != ErrTooManyRuns {
		t.Fatalf("65 runs = (%v, %v)", cursor, err)
	}
	if cursor, err := NewCursor(make([]memtable.FrozenRun, MaxRuns)); err != nil || cursor == nil {
		t.Fatalf("64 empty runs = (%v, %v)", cursor, err)
	}

	runA := makeRun(t, []inputEntry{{user: []byte("x"), sequence: 4, kind: internalkey.KindValue, value: []byte("a")}})
	runB := makeRun(t, []inputEntry{{user: []byte("y"), sequence: 3, kind: internalkey.KindValue, value: []byte("b")}})
	runs := []memtable.FrozenRun{runA, runB}
	cursor, err := NewCursor(runs)
	if err != nil {
		t.Fatal(err)
	}
	runs[0], runs[1] = runs[1], runs[0]
	first, ok := cursor.Next()
	if !ok {
		t.Fatal("cursor lost retained run handles")
	}
	first.InternalKey[0] ^= 0xff
	first.Value[0] ^= 0xff
	second, ok := cursor.Next()
	if !ok || string(second.Value) != "b" {
		t.Fatalf("next entry changed after returned entry mutation: %#v, %v", second, ok)
	}
	againCursor, err := NewCursor([]memtable.FrozenRun{runA})
	if err != nil {
		t.Fatal(err)
	}
	if again, ok := againCursor.Next(); !ok || string(again.Value) != "a" {
		t.Fatalf("returned output mutated source run: %#v, %v", again, ok)
	}
}

func TestIndependentCursorsReadFrozenRunsConcurrently(t *testing.T) {
	runs := make([]memtable.FrozenRun, 8)
	for index := range runs {
		runs[index] = makeRun(t, []inputEntry{{user: []byte{byte(index)}, sequence: uint64(index + 1), kind: internalkey.KindValue, value: []byte{byte(index + 8)}}})
	}
	want := referenceMerge(runs)
	const workers = 12
	results := make(chan []memtable.Entry, workers)
	errCh := make(chan error, workers)
	for worker := 0; worker < workers; worker++ {
		go func() {
			cursor, err := NewCursor(runs)
			if err != nil {
				errCh <- err
				return
			}
			results <- collect(cursor)
		}()
	}
	for worker := 0; worker < workers; worker++ {
		select {
		case err := <-errCh:
			t.Fatal(err)
		case got := <-results:
			if !entriesEqual(got, want) {
				t.Fatal("concurrent cursor result differs")
			}
		}
	}
}

func FuzzMergeMatchesReference(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 0, 2, 4, 1})
	f.Add([]byte{255, 0, 255, 1, 254, 0, 128, 1})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 512 {
			t.Skip()
		}
		runs := make([]*memtable.Memtable, 4)
		for index := range runs {
			runs[index] = memtable.New()
		}
		for index := 0; index+3 < len(data); index += 4 {
			run := int(data[index] % byte(len(runs)))
			userKey := []byte{data[index+1] % 16}
			sequence := uint64(data[index+2] % 8)
			value := []byte{data[index+3]}
			if data[index+3]&1 == 0 {
				if err := runs[run].Delete(userKey, sequence); err != nil {
					t.Fatal(err)
				}
			} else if err := runs[run].Put(userKey, value, sequence); err != nil {
				t.Fatal(err)
			}
		}
		frozen := make([]memtable.FrozenRun, len(runs))
		for index := range runs {
			frozen[index] = runs[index].Freeze()
		}
		cursor, err := NewCursor(frozen)
		if err != nil {
			t.Fatal(err)
		}
		if got, want := collect(cursor), referenceMerge(frozen); !entriesEqual(got, want) {
			t.Fatalf("fuzz merge differs: got %d entries, want %d", len(got), len(want))
		}
	})
}

func entriesEqual(left, right []memtable.Entry) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if !bytes.Equal(left[index].InternalKey, right[index].InternalKey) || !bytes.Equal(left[index].Value, right[index].Value) {
			return false
		}
	}
	return true
}
