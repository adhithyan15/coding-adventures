package storagelsmentrysourcemerge

import (
	"bytes"
	"errors"
	"fmt"
	"testing"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

type sliceSource struct {
	entries []memtable.Entry
	index   int
	calls   int
	errAt   int
	err     error
}

func (source *sliceSource) Next() (memtable.Entry, bool, error) {
	source.calls++
	if source.err != nil && source.index == source.errAt {
		return memtable.Entry{}, false, source.err
	}
	if source.index >= len(source.entries) {
		return memtable.Entry{}, false, nil
	}
	entry := source.entries[source.index]
	source.index++
	return entry, true, nil
}

func encoded(t *testing.T, user string, sequence uint64, kind internalkey.Kind, value string) memtable.Entry {
	t.Helper()
	key, err := internalkey.Encode([]byte(user), sequence, kind)
	if err != nil {
		t.Fatal(err)
	}
	return memtable.Entry{InternalKey: key, Value: []byte(value)}
}

func newCursor(t *testing.T, sources []*sliceSource, limits Limits) *Cursor {
	t.Helper()
	interfaces := make([]EntrySource, len(sources))
	for index, source := range sources {
		interfaces[index] = source
	}
	cursor, err := NewCursor(interfaces, limits)
	if err != nil {
		t.Fatal(err)
	}
	return cursor
}

func TestCursorPreservesEarliestExactKeyAndAllDistinctVersions(t *testing.T) {
	first := &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 5, internalkey.KindValue, "first-source"),
		encoded(t, "a", 2, internalkey.KindDeletion, ""),
		encoded(t, "z", 1, internalkey.KindValue, "first-z"),
	}}
	second := &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 5, internalkey.KindValue, "second-source"),
		encoded(t, "a", 3, internalkey.KindValue, "middle-version"),
		encoded(t, "z", 1, internalkey.KindValue, "second-z"),
	}}
	cursor := newCursor(t, []*sliceSource{first, second}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 128})
	wantValues := []string{"first-source", "middle-version", "", "first-z"}
	wantSequences := []uint64{5, 3, 2, 1}
	wantUsers := []string{"a", "a", "a", "z"}
	for index := range wantValues {
		entry, ok, err := cursor.Next()
		if err != nil || !ok {
			t.Fatalf("Next %d=(%+v,%t,%v)", index, entry, ok, err)
		}
		parsed, err := internalkey.Decode(entry.InternalKey)
		if err != nil || string(parsed.UserKey) != wantUsers[index] || parsed.Sequence != wantSequences[index] || string(entry.Value) != wantValues[index] {
			t.Fatalf("Next %d=(%+v,%v) decoded=(%+v,%v)", index, entry, err, parsed, err)
		}
	}
	if entry, ok, err := cursor.Next(); err != nil || ok || !isZeroEntry(entry) {
		t.Fatalf("EOF Next=(%+v,%t,%v)", entry, ok, err)
	}
	if got := second.calls; got != 4 { // prime + two records + EOF after its final key tie
		t.Fatalf("second-source calls=%d", got)
	}
}

func TestConstructorPreflightsAllSourceSlotsBeforeReading(t *testing.T) {
	first := &sliceSource{entries: []memtable.Entry{encoded(t, "a", 1, internalkey.KindValue, "v")}}
	var typedNil *sliceSource
	if cursor, err := NewCursor([]EntrySource{first, typedNil}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 64}); cursor != nil || err != ErrNilSource {
		t.Fatalf("typed nil result=(%v,%v)", cursor, err)
	}
	if first.calls != 0 {
		t.Fatalf("preflight read first source %d times", first.calls)
	}
	if cursor, err := NewCursor([]EntrySource{first}, Limits{MaxFanIn: 0}); cursor != nil || err != ErrInvalidLimits {
		t.Fatalf("invalid limits result=(%v,%v)", cursor, err)
	}
	if first.calls != 0 {
		t.Fatalf("invalid limits read source %d times", first.calls)
	}
	if cursor, err := NewCursor([]EntrySource{first, &sliceSource{}}, Limits{MaxFanIn: 1}); cursor != nil || err != ErrSourceLimit {
		t.Fatalf("source limit result=(%v,%v)", cursor, err)
	}
	if first.calls != 0 {
		t.Fatalf("source-limit preflight read first source %d times", first.calls)
	}
}

func TestHeadByteLimitAppliesAtPrimeAndReplacement(t *testing.T) {
	first := &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 2, internalkey.KindValue, "x"),
		encoded(t, "b", 1, internalkey.KindValue, "0123456789"),
	}}
	second := &sliceSource{entries: []memtable.Entry{encoded(t, "c", 1, internalkey.KindValue, "y")}}
	if cursor, err := NewCursor([]EntrySource{first, second}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 19}); cursor != nil || err != ErrRetainedHeadBytes {
		t.Fatalf("prime limit result=(%v,%v)", cursor, err)
	}
	if first.calls != 1 || second.calls != 1 {
		t.Fatalf("prime stopped at wrong source: calls=%d,%d", first.calls, second.calls)
	}

	first = &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 2, internalkey.KindValue, "x"),
		encoded(t, "b", 1, internalkey.KindValue, "0123456789"),
	}}
	second = &sliceSource{entries: []memtable.Entry{encoded(t, "c", 1, internalkey.KindValue, "y")}}
	cursor := newCursor(t, []*sliceSource{first, second}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 20})
	entry, ok, err := cursor.Next()
	if err != ErrRetainedHeadBytes || ok || !isZeroEntry(entry) {
		t.Fatalf("replacement-limit Next=(%+v,%t,%v)", entry, ok, err)
	}
	if first.calls != 2 || second.calls != 1 {
		t.Fatalf("replacement calls=%d,%d", first.calls, second.calls)
	}
	if _, ok, gotErr := cursor.Next(); gotErr != ErrRetainedHeadBytes || ok || first.calls != 2 || second.calls != 1 {
		t.Fatalf("terminal Next=(%t,%v), calls=%d,%d", ok, gotErr, first.calls, second.calls)
	}
}

func TestSourceOrderAndMalformedKeysAreTerminal(t *testing.T) {
	unordered := &sliceSource{entries: []memtable.Entry{
		encoded(t, "b", 1, internalkey.KindValue, "b"),
		encoded(t, "a", 1, internalkey.KindValue, "a"),
	}}
	cursor := newCursor(t, []*sliceSource{unordered}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 64})
	if entry, ok, err := cursor.Next(); err != ErrSourceOrder || ok || !isZeroEntry(entry) {
		t.Fatalf("unordered Next=(%+v,%t,%v)", entry, ok, err)
	}
	if calls := unordered.calls; calls != 2 {
		t.Fatalf("unordered calls=%d", calls)
	}
	if _, _, err := cursor.Next(); err != ErrSourceOrder || unordered.calls != 2 {
		t.Fatalf("terminal unordered call err=%v calls=%d", err, unordered.calls)
	}
	duplicate := &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 1, internalkey.KindValue, "first"),
		encoded(t, "a", 1, internalkey.KindValue, "duplicate"),
	}}
	cursor = newCursor(t, []*sliceSource{duplicate}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 64})
	if _, ok, err := cursor.Next(); err != ErrSourceOrder || ok {
		t.Fatalf("duplicate source key Next=(%t,%v)", ok, err)
	}

	malformed := &sliceSource{entries: []memtable.Entry{{InternalKey: []byte("bad")}}}
	if cursor, err := NewCursor([]EntrySource{malformed}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 64}); cursor != nil || err != internalkey.ErrInvalidKeyWidth {
		t.Fatalf("malformed key result=(%v,%v)", cursor, err)
	}
	malformedAfterHead := &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 1, internalkey.KindValue, "first"),
		{InternalKey: []byte("bad")},
	}}
	cursor = newCursor(t, []*sliceSource{malformedAfterHead}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 64})
	if entry, ok, err := cursor.Next(); err != internalkey.ErrInvalidKeyWidth || ok || !isZeroEntry(entry) {
		t.Fatalf("malformed advance Next=(%+v,%t,%v)", entry, ok, err)
	}
	if _, _, err := cursor.Next(); err != internalkey.ErrInvalidKeyWidth || malformedAfterHead.calls != 2 {
		t.Fatalf("malformed terminal err=%v calls=%d", err, malformedAfterHead.calls)
	}
}

func TestPrimeErrorIsExactAndStopsBeforeLaterSources(t *testing.T) {
	sentinel := errors.New("prime failed")
	first := &sliceSource{errAt: 0, err: sentinel}
	second := &sliceSource{}
	if cursor, err := NewCursor([]EntrySource{first, second}, Limits{MaxFanIn: 2}); cursor != nil || err != sentinel {
		t.Fatalf("prime result=(%v,%v)", cursor, err)
	}
	if first.calls != 1 || second.calls != 0 {
		t.Fatalf("prime calls=%d,%d", first.calls, second.calls)
	}
}

func TestSourceErrorIsRawTerminalAndPreservesEmittedPrefix(t *testing.T) {
	sentinel := errors.New("read refused")
	first := &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 3, internalkey.KindValue, "prefix"),
		encoded(t, "c", 1, internalkey.KindValue, "later"),
	}, errAt: 2, err: sentinel}
	second := &sliceSource{entries: []memtable.Entry{encoded(t, "b", 2, internalkey.KindValue, "middle")}}
	cursor := newCursor(t, []*sliceSource{first, second}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 128})
	entry, ok, err := cursor.Next()
	if err != nil || !ok || string(entry.Value) != "prefix" {
		t.Fatalf("prefix Next=(%+v,%t,%v)", entry, ok, err)
	}
	entry, ok, err = cursor.Next()
	if err != nil || !ok || string(entry.Value) != "middle" {
		t.Fatalf("second prefix Next=(%+v,%t,%v)", entry, ok, err)
	}
	entry, ok, err = cursor.Next()
	if err != sentinel || ok || !isZeroEntry(entry) {
		t.Fatalf("failed cohort Next=(%+v,%t,%v)", entry, ok, err)
	}
	calls := first.calls
	if _, ok, gotErr := cursor.Next(); gotErr != sentinel || ok || first.calls != calls {
		t.Fatalf("terminal Next=(%t,%v), calls=%d want %d", ok, gotErr, first.calls, calls)
	}
}

func TestTieAdvanceFailureDoesNotEmitPartialCohort(t *testing.T) {
	sentinel := errors.New("second tie source failed")
	first := &sliceSource{entries: []memtable.Entry{
		encoded(t, "a", 1, internalkey.KindValue, "winner"),
		encoded(t, "b", 1, internalkey.KindValue, "next"),
	}}
	second := &sliceSource{entries: []memtable.Entry{encoded(t, "a", 1, internalkey.KindValue, "duplicate")}, errAt: 1, err: sentinel}
	cursor := newCursor(t, []*sliceSource{first, second}, Limits{MaxFanIn: 2, MaxRetainedHeadBytes: 128})
	if entry, ok, err := cursor.Next(); err != sentinel || ok || !isZeroEntry(entry) {
		t.Fatalf("tie failure Next=(%+v,%t,%v)", entry, ok, err)
	}
	if first.calls != 2 || second.calls != 2 {
		t.Fatalf("tie advancement calls=%d,%d", first.calls, second.calls)
	}
}

func TestRetainedAndReturnedBytesAreDetached(t *testing.T) {
	entry := encoded(t, "a", 2, internalkey.KindValue, "stable")
	source := &sliceSource{entries: []memtable.Entry{entry, encoded(t, "b", 1, internalkey.KindValue, "next")}}
	cursor := newCursor(t, []*sliceSource{source}, Limits{MaxFanIn: 1, MaxRetainedHeadBytes: 64})
	for index := range entry.InternalKey {
		entry.InternalKey[index] = 'x'
	}
	for index := range entry.Value {
		entry.Value[index] = 'x'
	}
	winner, ok, err := cursor.Next()
	if err != nil || !ok || string(winner.Value) != "stable" {
		t.Fatalf("detached head Next=(%+v,%t,%v)", winner, ok, err)
	}
	for index := range winner.InternalKey {
		winner.InternalKey[index] = 'q'
	}
	for index := range winner.Value {
		winner.Value[index] = 'q'
	}
	if next, ok, err := cursor.Next(); err != nil || !ok || string(next.Value) != "next" {
		t.Fatalf("mutating emitted entry changed cursor: (%+v,%t,%v)", next, ok, err)
	}
	if _, ok, err := cursor.Next(); err != nil || ok {
		t.Fatalf("EOF Next=(%t,%v)", ok, err)
	}
	callsAtEOF := source.calls
	if _, ok, err := cursor.Next(); err != nil || ok || source.calls != callsAtEOF {
		t.Fatalf("post-EOF Next=(%t,%v), calls=%d want %d", ok, err, source.calls, callsAtEOF)
	}
}

func TestEmptyCursorAndFanInOne(t *testing.T) {
	cursor, err := NewCursor(nil, Limits{MaxFanIn: 1})
	if err != nil || cursor == nil {
		t.Fatalf("empty cursor=(%v,%v)", cursor, err)
	}
	if entry, ok, err := cursor.Next(); err != nil || ok || !isZeroEntry(entry) {
		t.Fatalf("empty Next=(%+v,%t,%v)", entry, ok, err)
	}
	emptySource := &sliceSource{}
	primed, err := NewCursor([]EntrySource{emptySource}, Limits{MaxFanIn: 1})
	if err != nil {
		t.Fatal(err)
	}
	for range 2 {
		if _, ok, err := primed.Next(); err != nil || ok {
			t.Fatalf("primed EOF=(%t,%v)", ok, err)
		}
	}
	if emptySource.calls != 1 {
		t.Fatalf("source touched after EOF: calls=%d", emptySource.calls)
	}
	if _, _, err := (*Cursor)(nil).Next(); err != ErrNilCursor {
		t.Fatalf("nil cursor error=%v", err)
	}
}

func FuzzMergedSortedSources(f *testing.F) {
	f.Add([]byte{0, 3, 1, 2, 4, 0})
	f.Add([]byte{7, 7, 7, 7, 7})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			input = input[:64]
		}
		if len(input) == 0 {
			input = []byte{0}
		}
		fanIn := int(input[0]%8) + 1
		sources := make([]*sliceSource, fanIn)
		interfaces := make([]EntrySource, fanIn)
		want := make([]memtable.Entry, 0)
		for sourceIndex := 0; sourceIndex < fanIn; sourceIndex++ {
			start := 1 + sourceIndex*7
			count := 0
			if start < len(input) {
				count = int(input[start] % 7)
			}
			entries := make([]memtable.Entry, count)
			for index := 0; index < count; index++ {
				user := fmt.Sprintf("s%02d-%02d", sourceIndex, index)
				value := fmt.Sprintf("v-%02x", input[(start+index)%len(input)])
				entries[index] = encoded(t, user, uint64(index+1), internalkey.KindValue, value)
				want = append(want, entries[index])
			}
			sources[sourceIndex] = &sliceSource{entries: entries}
			interfaces[sourceIndex] = sources[sourceIndex]
		}
		cursor, err := NewCursor(interfaces, Limits{MaxFanIn: fanIn, MaxRetainedHeadBytes: 1 << 20})
		if err != nil {
			t.Fatal(err)
		}
		for outputIndex := 0; ; outputIndex++ {
			got, ok, err := cursor.Next()
			if err != nil {
				t.Fatalf("Next %d: %v", outputIndex, err)
			}
			if !ok {
				if outputIndex != len(want) {
					t.Fatalf("output length=%d want %d", outputIndex, len(want))
				}
				break
			}
			if !bytes.Equal(got.InternalKey, want[outputIndex].InternalKey) || !bytes.Equal(got.Value, want[outputIndex].Value) {
				t.Fatalf("output %d=(%x,%q), want (%x,%q)", outputIndex, got.InternalKey, got.Value, want[outputIndex].InternalKey, want[outputIndex].Value)
			}
		}
	})
}

func isZeroEntry(entry memtable.Entry) bool {
	return len(entry.InternalKey) == 0 && len(entry.Value) == 0
}
