package storageboundeddirectorylisting

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"reflect"
	"slices"
	"sort"
	"strings"
	"testing"
)

type testEntry struct {
	name      string
	calls     int
	panicName bool
}

func (entry *testEntry) Name() string {
	entry.calls++
	if entry.panicName {
		panic("entry Name panic")
	}
	return entry.name
}
func (*testEntry) IsDir() bool                { return false }
func (*testEntry) Type() fs.FileMode          { return 0 }
func (*testEntry) Info() (fs.FileInfo, error) { return nil, fs.ErrNotExist }

type readStep struct {
	entries []fs.DirEntry
	err     error
}

type testStream struct {
	entries    []fs.DirEntry
	steps      []readStep
	position   int
	requests   []int
	closeCalls int
	closeErr   error
	badRequest bool
	panicRead  bool
}

func (stream *testStream) ReadDir(n int) ([]fs.DirEntry, error) {
	stream.requests = append(stream.requests, n)
	if stream.panicRead {
		panic("ReadDir panic")
	}
	if n <= 0 {
		stream.badRequest = true
		return nil, errors.New("ReadDir requires a positive count")
	}
	if stream.steps != nil {
		if len(stream.steps) == 0 {
			return nil, io.EOF
		}
		step := stream.steps[0]
		stream.steps = stream.steps[1:]
		return step.entries, step.err
	}
	remaining := len(stream.entries) - stream.position
	if remaining <= 0 {
		return nil, io.EOF
	}
	count := min(remaining, n)
	batch := stream.entries[stream.position : stream.position+count]
	stream.position += count
	if count < n {
		return batch, io.EOF
	}
	return batch, nil
}

func (stream *testStream) Close() error {
	stream.closeCalls++
	return stream.closeErr
}

type typedNilStream struct{}

func (*typedNilStream) ReadDir(int) ([]fs.DirEntry, error) { panic("called typed nil ReadDir") }
func (*typedNilStream) Close() error                       { panic("called typed nil Close") }

type typedNilEntry struct{}

func (*typedNilEntry) Name() string               { panic("called typed nil Name") }
func (*typedNilEntry) IsDir() bool                { panic("called typed nil IsDir") }
func (*typedNilEntry) Type() fs.FileMode          { panic("called typed nil Type") }
func (*typedNilEntry) Info() (fs.FileInfo, error) { panic("called typed nil Info") }

func TestCollectSortsDetachedNamesAndPreservesDuplicates(t *testing.T) {
	entries := []*testEntry{{name: "z"}, {name: "a"}, {name: "z"}}
	stream := &testStream{entries: []fs.DirEntry{entries[0], entries[1], entries[2]}}
	got, err := Collect(func() (Stream, error) { return stream, nil }, 3)
	if err != nil || !reflect.DeepEqual(got, []string{"a", "z", "z"}) {
		t.Fatalf("Collect=(%q,%v), want sorted duplicate names", got, err)
	}
	if stream.closeCalls != 1 || len(stream.requests) != 1 || stream.requests[0] != 4 {
		t.Fatalf("close/requests=%d/%v, want one close and cap+1 probe", stream.closeCalls, stream.requests)
	}
	if entries[0].calls != 1 || entries[1].calls != 1 || entries[2].calls != 1 {
		t.Fatalf("Name calls=%d/%d/%d", entries[0].calls, entries[1].calls, entries[2].calls)
	}
	got[0] = "changed"
	if entries[1].name != "a" {
		t.Fatal("returned slice mutation changed source entry")
	}
}

func TestCollectExactCapAndOverflowDoNotInspectExtraEntry(t *testing.T) {
	t.Run("exact cap", func(t *testing.T) {
		stream := &testStream{entries: []fs.DirEntry{&testEntry{name: "b"}, &testEntry{name: "a"}}}
		got, err := Collect(func() (Stream, error) { return stream, nil }, 2)
		if err != nil || !reflect.DeepEqual(got, []string{"a", "b"}) || stream.closeCalls != 1 {
			t.Fatalf("exact cap=(%q,%v), close=%d", got, err, stream.closeCalls)
		}
	})
	for _, extra := range []struct {
		name  string
		entry fs.DirEntry
	}{
		{name: "named", entry: &testEntry{name: "ignored"}},
		{name: "typed nil", entry: (*typedNilEntry)(nil)},
	} {
		t.Run(extra.name, func(t *testing.T) {
			first := &testEntry{name: "first"}
			second := &testEntry{name: "second"}
			stream := &testStream{entries: []fs.DirEntry{first, second, extra.entry}}
			got, err := Collect(func() (Stream, error) { return stream, nil }, 2)
			if err != ErrEntryLimit || got != nil || stream.closeCalls != 1 {
				t.Fatalf("overflow=(%q,%v), close=%d", got, err, stream.closeCalls)
			}
			if first.calls != 1 || second.calls != 1 {
				t.Fatalf("admitted Name calls=%d/%d", first.calls, second.calls)
			}
			if named, ok := extra.entry.(*testEntry); ok && named.calls != 0 {
				t.Fatalf("overflow entry Name called %d times", named.calls)
			}
		})
	}
}

func TestCollectZeroBudgetAndMaxUint64(t *testing.T) {
	empty := &testStream{}
	got, err := Collect(func() (Stream, error) { return empty, nil }, 0)
	if err != nil || len(got) != 0 || empty.closeCalls != 1 || !slices.Equal(empty.requests, []int{1}) {
		t.Fatalf("empty zero cap=(%q,%v), close=%d requests=%v", got, err, empty.closeCalls, empty.requests)
	}

	entry := &testEntry{name: "one"}
	overflow := &testStream{entries: []fs.DirEntry{entry}}
	got, err = Collect(func() (Stream, error) { return overflow, nil }, 0)
	if err != ErrEntryLimit || got != nil || entry.calls != 0 || overflow.closeCalls != 1 {
		t.Fatalf("nonempty zero cap=(%q,%v), Name=%d close=%d", got, err, entry.calls, overflow.closeCalls)
	}

	large := &testStream{entries: []fs.DirEntry{&testEntry{name: "finite"}}}
	got, err = Collect(func() (Stream, error) { return large, nil }, ^uint64(0))
	if err != nil || !reflect.DeepEqual(got, []string{"finite"}) || large.closeCalls != 1 || large.badRequest {
		t.Fatalf("MaxUint64 cap=(%q,%v), requests=%v bad=%t", got, err, large.requests, large.badRequest)
	}
}

func TestCollectOpenReadAndCloseErrorPrecedence(t *testing.T) {
	openErr := errors.New("directory open failed")
	stream := &testStream{closeErr: errors.New("close after open failure")}
	if got, err := Collect(func() (Stream, error) { return stream, openErr }, 4); err != openErr || got != nil || stream.closeCalls != 1 || len(stream.requests) != 0 {
		t.Fatalf("stream+open error=(%q,%v), close=%d reads=%v", got, err, stream.closeCalls, stream.requests)
	}
	if got, err := Collect(nil, 4); err != ErrNilOpenFunc || got != nil {
		t.Fatalf("nil opener=(%q,%v)", got, err)
	}
	if got, err := Collect(func() (Stream, error) { return nil, nil }, 4); err != ErrNilStream || got != nil {
		t.Fatalf("nil stream=(%q,%v)", got, err)
	}
	if got, err := Collect(func() (Stream, error) { var value *typedNilStream; return value, nil }, 4); err != ErrNilStream || got != nil {
		t.Fatalf("typed nil stream=(%q,%v)", got, err)
	}

	readErr := errors.New("directory read failed")
	closeErr := errors.New("directory close failed")
	entry := &testEntry{name: "uninspected"}
	readFailure := &testStream{steps: []readStep{{entries: []fs.DirEntry{entry}, err: readErr}}, closeErr: closeErr}
	if got, err := Collect(func() (Stream, error) { return readFailure, nil }, 3); err != readErr || got != nil || entry.calls != 0 || readFailure.closeCalls != 1 {
		t.Fatalf("raw read precedence=(%q,%v), Name=%d close=%d", got, err, entry.calls, readFailure.closeCalls)
	}

	closeFailure := &testStream{steps: []readStep{{err: io.EOF}}, closeErr: closeErr}
	if got, err := Collect(func() (Stream, error) { return closeFailure, nil }, 3); err != closeErr || got != nil || closeFailure.closeCalls != 1 {
		t.Fatalf("close failure=(%q,%v), close=%d", got, err, closeFailure.closeCalls)
	}
	limitAndClose := &testStream{entries: []fs.DirEntry{&testEntry{name: "a"}, &testEntry{name: "b"}}, closeErr: closeErr}
	if got, err := Collect(func() (Stream, error) { return limitAndClose, nil }, 1); err != ErrEntryLimit || got != nil || limitAndClose.closeCalls != 1 {
		t.Fatalf("limit/close precedence=(%q,%v), close=%d", got, err, limitAndClose.closeCalls)
	}
}

func TestCollectReadProtocolNoProgressAndNilEntry(t *testing.T) {
	readErr := errors.New("raw read error")
	first := &testEntry{name: "uninspected"}
	oversized := &testStream{steps: []readStep{{entries: []fs.DirEntry{first, &testEntry{name: "extra"}}, err: readErr}}}
	got, err := Collect(func() (Stream, error) { return oversized, nil }, 0)
	if err != ErrReadDirProtocol || got != nil || first.calls != 0 || oversized.closeCalls != 1 {
		t.Fatalf("oversized raw-error result=(%q,%v), Name=%d close=%d", got, err, first.calls, oversized.closeCalls)
	}

	wrappedEOF := fmt.Errorf("wrapped read EOF: %w", io.EOF)
	wrapped := &testStream{steps: []readStep{{entries: []fs.DirEntry{first}, err: wrappedEOF}}}
	got, err = Collect(func() (Stream, error) { return wrapped, nil }, 2)
	if err != wrappedEOF || got != nil || first.calls != 0 || wrapped.closeCalls != 1 {
		t.Fatalf("wrapped EOF raw-error precedence=(%q,%v), Name=%d close=%d", got, err, first.calls, wrapped.closeCalls)
	}

	noProgress := &testStream{steps: []readStep{{}}}
	got, err = Collect(func() (Stream, error) { return noProgress, nil }, 2)
	if err != io.ErrNoProgress || got != nil || noProgress.closeCalls != 1 {
		t.Fatalf("no-progress=(%q,%v), close=%d", got, err, noProgress.closeCalls)
	}

	nilEntryStream := &testStream{steps: []readStep{{entries: []fs.DirEntry{(*typedNilEntry)(nil)}, err: io.EOF}}}
	got, err = Collect(func() (Stream, error) { return nilEntryStream, nil }, 1)
	if err != ErrNilEntry || got != nil || nilEntryStream.closeCalls != 1 {
		t.Fatalf("nil entry=(%q,%v), close=%d", got, err, nilEntryStream.closeCalls)
	}
}

func TestCollectPartialEntriesWithEOFAndReadDirRequestBounds(t *testing.T) {
	entries := []fs.DirEntry{&testEntry{name: "b"}, &testEntry{name: "a"}}
	stream := &testStream{steps: []readStep{{entries: entries, err: io.EOF}}}
	got, err := Collect(func() (Stream, error) { return stream, nil }, 8)
	if err != nil || !reflect.DeepEqual(got, []string{"a", "b"}) || stream.closeCalls != 1 {
		t.Fatalf("partial EOF=(%q,%v), close=%d", got, err, stream.closeCalls)
	}
	for _, request := range stream.requests {
		if request <= 0 || request > readDirBatchSize {
			t.Fatalf("invalid ReadDir request %d", request)
		}
	}
}

func TestCollectClosesStreamWhenReadOrAdmittedNamePanics(t *testing.T) {
	for _, tc := range []struct {
		name   string
		stream *testStream
	}{
		{name: "ReadDir", stream: &testStream{panicRead: true}},
		{name: "Name", stream: &testStream{entries: []fs.DirEntry{&testEntry{name: "panic", panicName: true}}}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var panicValue any
			func() {
				defer func() { panicValue = recover() }()
				_, _ = Collect(func() (Stream, error) { return tc.stream, nil }, 2)
			}()
			if panicValue == nil {
				t.Fatal("expected callback panic")
			}
			if tc.stream.closeCalls != 1 {
				t.Fatalf("Close calls=%d, want one after panic", tc.stream.closeCalls)
			}
		})
	}
}

func FuzzCollectBoundedNames(f *testing.F) {
	f.Add(uint8(0), []byte{})
	f.Add(uint8(3), []byte("b|a|b"))
	f.Add(uint8(2), []byte("x|y|z"))
	f.Add(uint8(255), []byte(strings.Repeat("n|", 128)))
	f.Fuzz(func(t *testing.T, cap uint8, encoded []byte) {
		if len(encoded) > 256 {
			encoded = encoded[:256]
		}
		parts := strings.Split(string(encoded), "|")
		entries := make([]fs.DirEntry, len(parts))
		want := make([]string, len(parts))
		for index, name := range parts {
			entries[index] = &testEntry{name: name}
			want[index] = name
		}
		stream := &testStream{entries: entries}
		got, err := Collect(func() (Stream, error) { return stream, nil }, uint64(cap))
		if len(entries) > int(cap) {
			if err != ErrEntryLimit || got != nil {
				t.Fatalf("cap=%d entries=%d: result=(%q,%v), want atomic limit refusal", cap, len(entries), got, err)
			}
			for index := uint64(0); index < uint64(cap); index++ {
				if entries[index].(*testEntry).calls != 1 {
					t.Fatalf("admitted entry %d Name calls=%d", index, entries[index].(*testEntry).calls)
				}
			}
			if entries[cap].(*testEntry).calls != 0 {
				t.Fatalf("overflow entry Name calls=%d", entries[cap].(*testEntry).calls)
			}
		} else {
			if err != nil {
				t.Fatalf("cap=%d entries=%d: %v", cap, len(entries), err)
			}
			sort.Strings(want)
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("cap=%d names=%q, want %q", cap, got, want)
			}
			for index := range entries {
				if entries[index].(*testEntry).calls != 1 {
					t.Fatalf("entry %d Name calls=%d", index, entries[index].(*testEntry).calls)
				}
			}
		}
		if stream.closeCalls != 1 {
			t.Fatalf("stream close calls=%d", stream.closeCalls)
		}
		for _, request := range stream.requests {
			if request <= 0 || request > readDirBatchSize {
				t.Fatalf("invalid batch request %d", request)
			}
		}
	})
}
