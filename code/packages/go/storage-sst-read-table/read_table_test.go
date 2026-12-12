package storagesstreadtable

import (
	"bytes"
	"errors"
	"io"
	"os"
	"sync"
	"sync/atomic"
	"testing"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstindexsearch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
	storagessttableindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index"
)

type sourceBlock struct {
	key     []byte
	payload []byte
}

type readEvent struct {
	offset int64
	size   int
}

type tracedReader struct {
	data   []byte
	mu     sync.Mutex
	reads  []readEvent
	err    error
	faults map[int]error
}

func (reader *tracedReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.mu.Lock()
	defer reader.mu.Unlock()
	reader.reads = append(reader.reads, readEvent{offset: offset, size: len(destination)})
	if err := reader.faults[len(reader.reads)-1]; err != nil {
		return 0, err
	}
	if reader.err != nil {
		return 0, reader.err
	}
	if reader.err != nil {
		return 0, reader.err
	}
	if offset < 0 || offset+int64(len(destination)) > int64(len(reader.data)) {
		return 0, io.EOF
	}
	return copy(destination, reader.data[offset:offset+int64(len(destination))]), nil
}

func (reader *tracedReader) snapshotReads() []readEvent {
	reader.mu.Lock()
	defer reader.mu.Unlock()
	return append([]readEvent(nil), reader.reads...)
}

var errRead = errors.New("table reader failure")

func encodeBlock(t *testing.T, entries []storagesstrestartblock.Entry, interval int) []byte {
	t.Helper()
	payload, err := storagesstrestartblock.Encode(entries, interval)
	if err != nil {
		t.Fatal(err)
	}
	return payload
}

func buildTable(t *testing.T, blocks []sourceBlock, indexKeys [][]byte) []byte {
	return buildTableWithGap(t, blocks, indexKeys, 0)
}

func buildTableWithGap(t *testing.T, blocks []sourceBlock, indexKeys [][]byte, gapBytes int) []byte {
	t.Helper()
	var file []byte
	handles := make([]storagesstblockhandle.Handle, len(blocks))
	for i, block := range blocks {
		if i == 1 && gapBytes > 0 {
			file = append(file, bytes.Repeat([]byte{0xff}, gapBytes)...)
		}
		framed, err := storagesstblocktrailer.Encode(block.payload)
		if err != nil {
			t.Fatal(err)
		}
		handles[i] = storagesstblockhandle.Handle{Offset: uint64(len(file)), Size: uint64(len(block.payload))}
		file = append(file, framed...)
	}
	metaPayload, err := storagesstrestartblock.Encode(nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	metaHandle := storagesstblockhandle.Handle{Offset: uint64(len(file)), Size: uint64(len(metaPayload))}
	metaFrame, err := storagesstblocktrailer.Encode(metaPayload)
	if err != nil {
		t.Fatal(err)
	}
	file = append(file, metaFrame...)
	indexEntries := make([]storagessttableindex.Entry, len(indexKeys))
	for i, key := range indexKeys {
		indexEntries[i] = storagessttableindex.Entry{Key: key, Handle: handles[i]}
	}
	indexPayload, err := storagessttableindex.Encode(indexEntries)
	if err != nil {
		t.Fatal(err)
	}
	indexHandle := storagesstblockhandle.Handle{Offset: uint64(len(file)), Size: uint64(len(indexPayload))}
	indexFrame, err := storagesstblocktrailer.Encode(indexPayload)
	if err != nil {
		t.Fatal(err)
	}
	file = append(file, indexFrame...)
	footer, err := storagessttablefooter.Encode(storagessttablefooter.Footer{Metaindex: metaHandle, Index: indexHandle})
	if err != nil {
		t.Fatal(err)
	}
	return append(file, footer...)
}

func TestOpenAndSeekRealFileCandidateOrder(t *testing.T) {
	blocks := []sourceBlock{
		{key: []byte("a"), payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a1"), Value: []byte("first")}}, 1)},
		{key: []byte("m"), payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("m1"), Value: []byte("middle")}}, 1)},
		{key: []byte("z"), payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("z1"), Value: []byte("last")}}, 1)},
	}
	contents := buildTable(t, blocks, [][]byte{[]byte("a"), []byte("m"), []byte("z")})
	path := t.TempDir() + "/table.sst"
	if err := os.WriteFile(path, contents, 0o600); err != nil {
		t.Fatal(err)
	}
	file, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	reader := &countingReaderAt{ReaderAt: file}
	table, err := Open(reader, int64(len(contents)), storagesstindexsearch.Comparator(func(left, right []byte) (int, error) {
		return bytes.Compare(left, right), nil
	}))
	if err != nil {
		t.Fatal(err)
	}
	if reader.calls != 2 {
		t.Fatalf("Open reads = %d, want footer and index only", reader.calls)
	}
	for _, tc := range []struct {
		query string
		index int
		found bool
	}{{"0", 0, true}, {"a", 0, true}, {"b", 1, true}, {"m", 1, true}, {"zz", 3, false}} {
		before := reader.calls
		block, found, err := table.SeekBlock([]byte(tc.query))
		if err != nil || found != tc.found {
			t.Fatalf("SeekBlock(%q) = found %v, err %v", tc.query, found, err)
		}
		if found {
			if reader.calls != before+1 {
				t.Fatalf("candidate read count = %d, want exactly one", reader.calls-before)
			}
			entry, ok := block.Cursor().Next()
			if !ok || !bytes.Equal(entry.Value, []byte([]string{"first", "middle", "last"}[tc.index])) {
				t.Fatalf("selected block entry = %+v, %v", entry, ok)
			}
		} else {
			if reader.calls != before || block.EntryCount() != 0 {
				t.Fatalf("missing candidate performed read or returned data")
			}
		}
	}
}

func TestGetExactRecordsAcrossCandidateBlocks(t *testing.T) {
	blocks := []sourceBlock{
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{
			{Key: []byte("a"), Value: []byte("one")},
			{Key: []byte("c"), Value: []byte{}},
		}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{
			{Key: []byte("g"), Value: []byte("seven")},
			{Key: []byte("z"), Value: []byte("last")},
		}, 1)},
	}
	contents := buildTable(t, blocks, [][]byte{[]byte("c"), []byte("z")})
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	initialReads := len(reader.snapshotReads())
	for _, tc := range []struct {
		key   string
		value string
		found bool
		reads int
	}{{"a", "one", true, 1}, {"c", "", true, 1}, {"b", "", false, 1}, {"g", "seven", true, 1}, {"y", "", false, 1}, {"zz", "", false, 0}} {
		before := len(reader.snapshotReads())
		value, found, err := table.Get([]byte(tc.key))
		if err != nil || found != tc.found || (found && string(value) != tc.value) || (!found && value != nil) {
			t.Fatalf("Get(%q) = (%q,%v,%v), want (%q,%v,nil)", tc.key, value, found, err, tc.value, tc.found)
		}
		if got := len(reader.snapshotReads()) - before; got != tc.reads {
			t.Fatalf("Get(%q) data reads = %d, want %d", tc.key, got, tc.reads)
		}
	}
	if initialReads != 2 {
		t.Fatalf("Open reads = %d, want footer and index", initialReads)
	}
}

func TestTableLowerBoundCrossesCoveredSeparatorGap(t *testing.T) {
	blocks := []sourceBlock{
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a"), Value: []byte("one")}, {Key: []byte("c"), Value: []byte("three")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("f"), Value: []byte("six")}, {Key: []byte("h"), Value: []byte("eight")}}, 1)},
	}
	reader := &tracedReader{data: buildTable(t, blocks, [][]byte{[]byte("d"), []byte("z")})}
	table, err := Open(reader, int64(len(reader.data)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	if got := len(reader.snapshotReads()); got != 2 {
		t.Fatalf("Open reads=%d, want metadata reads only", got)
	}
	for _, test := range []struct {
		query string
		key   string
		value string
		found bool
		reads int
	}{
		{query: "", key: "a", value: "one", found: true, reads: 1},
		{query: "b", key: "c", value: "three", found: true, reads: 1},
		{query: "c", key: "c", value: "three", found: true, reads: 1},
		{query: "d", key: "f", value: "six", found: true, reads: 2},
		{query: "e", key: "f", value: "six", found: true, reads: 1},
		{query: "i", found: false, reads: 1},
		{query: "zz", found: false, reads: 0},
	} {
		before := len(reader.snapshotReads())
		entry, found, err := table.LowerBound([]byte(test.query))
		if err != nil || found != test.found || (found && (string(entry.Key) != test.key || string(entry.Value) != test.value)) || (!found && (entry.Key != nil || entry.Value != nil)) {
			t.Fatalf("LowerBound(%q)=(%q,%q,%v,%v)", test.query, entry.Key, entry.Value, found, err)
		}
		if got := len(reader.snapshotReads()) - before; got != test.reads {
			t.Fatalf("LowerBound(%q) data reads=%d, want %d", test.query, got, test.reads)
		}
	}
}

func TestTableLowerBoundStopsOnFirstOrNextBlockFault(t *testing.T) {
	blocks := []sourceBlock{
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a"), Value: []byte("one")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("e"), Value: []byte("five")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("i"), Value: []byte("nine")}}, 1)},
	}
	contents := buildTable(t, blocks, [][]byte{[]byte("c"), []byte("g"), []byte("z")})
	t.Run("candidate read", func(t *testing.T) {
		reader := &tracedReader{data: contents}
		table, err := Open(reader, int64(len(contents)), bytesComparator)
		if err != nil {
			t.Fatal(err)
		}
		reader.err = errRead
		entry, found, err := table.LowerBound([]byte("b"))
		if err != errRead || found || entry.Key != nil || len(reader.snapshotReads()) != 3 {
			t.Fatalf("LowerBound=(%+v,%v,%v), reads=%v", entry, found, err, reader.snapshotReads())
		}
	})
	t.Run("successor read", func(t *testing.T) {
		reader := &tracedReader{data: contents}
		table, err := Open(reader, int64(len(contents)), bytesComparator)
		if err != nil {
			t.Fatal(err)
		}
		reader.faults = map[int]error{3: errRead}
		entry, found, err := table.LowerBound([]byte("b"))
		if err != errRead || found || entry.Key != nil || len(reader.snapshotReads()) != 4 {
			t.Fatalf("LowerBound=(%+v,%v,%v), reads=%v", entry, found, err, reader.snapshotReads())
		}
	})
}

func TestTableLowerBoundReturnsDetachedEntryAndKeepsDescendingOrder(t *testing.T) {
	blocks := []sourceBlock{
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("z"), Value: []byte("top")}, {Key: []byte("m"), Value: []byte("middle")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a"), Value: []byte("bottom")}}, 1)},
	}
	contents := buildTable(t, blocks, [][]byte{[]byte("m"), []byte("a")})
	descending := func(left, right []byte) (int, error) { return bytes.Compare(right, left), nil }
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), descending)
	if err != nil {
		t.Fatal(err)
	}
	entry, found, err := table.LowerBound([]byte("n"))
	if err != nil || !found || string(entry.Key) != "m" {
		t.Fatalf("descending LowerBound=(%+v,%v,%v)", entry, found, err)
	}
	entry.Key[0] = 'X'
	entry.Value[0] = 'X'
	again, found, err := table.LowerBound([]byte("n"))
	if err != nil || !found || string(again.Key) != "m" || string(again.Value) != "middle" {
		t.Fatalf("result mutation escaped: (%+v,%v,%v)", again, found, err)
	}
	if entry, found, err := (Table{}).LowerBound([]byte("n")); err != ErrUnopenedTable || found || entry.Key != nil || entry.Value != nil {
		t.Fatalf("zero table LowerBound=(%+v,%v,%v)", entry, found, err)
	}
}

func FuzzTableLowerBound(F *testing.F) {
	F.Add([]byte(""))
	F.Add([]byte("b"))
	F.Add([]byte("d"))
	F.Add([]byte("e"))
	F.Add([]byte("zz"))
	F.Fuzz(func(t *testing.T, query []byte) {
		if len(query) > 64 {
			t.Skip()
		}
		blocks := []sourceBlock{
			{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a")}, {Key: []byte("c")}}, 1)},
			{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("f")}, {Key: []byte("h")}}, 1)},
		}
		contents := buildTable(t, blocks, [][]byte{[]byte("d"), []byte("z")})
		reader := &tracedReader{data: contents}
		table, err := Open(reader, int64(len(contents)), bytesComparator)
		if err != nil {
			t.Fatal(err)
		}
		entry, found, err := table.LowerBound(query)
		if err != nil {
			t.Fatal(err)
		}
		var want []byte
		for _, key := range [][]byte{[]byte("a"), []byte("c"), []byte("f"), []byte("h")} {
			if bytes.Compare(key, query) >= 0 {
				want = key
				break
			}
		}
		if found != (want != nil) || (found && !bytes.Equal(entry.Key, want)) {
			t.Fatalf("LowerBound(%x)=(%x,%v), want (%x,%v)", query, entry.Key, found, want, want != nil)
		}
	})
}

func TestGetUsesTheOpenComparatorForEquivalentEncodings(t *testing.T) {
	payload := encodeBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("Alpha"), Value: []byte("first")},
		{Key: []byte("Bravo"), Value: []byte{}},
	}, 1)
	contents := buildTable(t, []sourceBlock{{payload: payload}}, [][]byte{[]byte("Bravo")})
	reader := &tracedReader{data: contents}
	compare := func(left, right []byte) (int, error) {
		return bytes.Compare(bytes.ToLower(left), bytes.ToLower(right)), nil
	}
	table, err := Open(reader, int64(len(contents)), compare)
	if err != nil {
		t.Fatal(err)
	}
	value, found, err := table.Get([]byte("bRAvO"))
	if err != nil || !found || value == nil || len(value) != 0 {
		t.Fatalf("equivalent encoding Get = (%#v,%v,%v), want a present empty value", value, found, err)
	}
}

func TestGetUsesDescendingOrderAndPreservesGappedBlocks(t *testing.T) {
	descendingBlocks := []sourceBlock{
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("z"), Value: []byte("top")}, {Key: []byte("m"), Value: []byte("middle")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a"), Value: []byte("bottom")}}, 1)},
	}
	contents := buildTable(t, descendingBlocks, [][]byte{[]byte("m"), []byte("a")})
	reader := &tracedReader{data: contents}
	descending := func(left, right []byte) (int, error) { return bytes.Compare(right, left), nil }
	table, err := Open(reader, int64(len(contents)), descending)
	if err != nil {
		t.Fatal(err)
	}
	value, found, err := table.Get([]byte("m"))
	if err != nil || !found || string(value) != "middle" {
		t.Fatalf("descending Get = (%q,%v,%v)", value, found, err)
	}

	gappedBlocks := []sourceBlock{{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("first"), Value: []byte("one")}}, 1)}, {payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("last"), Value: []byte("two")}}, 1)}}
	gappedReader := &tracedReader{data: buildTableWithGap(t, gappedBlocks, [][]byte{[]byte("first"), []byte("last")}, 13)}
	gapped, err := Open(gappedReader, int64(len(gappedReader.data)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	value, found, err = gapped.Get([]byte("last"))
	if err != nil || !found || string(value) != "two" {
		t.Fatalf("gapped Get = (%q,%v,%v)", value, found, err)
	}
}

func TestGetPreservesSelectedBlockValidationAndReadErrors(t *testing.T) {
	blocks := []sourceBlock{{payload: encodeBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("a"), Value: []byte("first")},
		{Key: []byte("c"), Value: []byte("candidate")},
		{Key: []byte("z"), Value: []byte("later")},
	}, 1)}}
	reader := &tracedReader{data: buildTable(t, blocks, [][]byte{[]byte("z")})}
	var failLater atomic.Bool
	compare := func(left, right []byte) (int, error) {
		if failLater.Load() && bytes.Equal(left, []byte("z")) && bytes.Equal(right, []byte("z")) {
			return 0, errRead
		}
		return bytes.Compare(left, right), nil
	}
	table, err := Open(reader, int64(len(reader.data)), compare)
	if err != nil {
		t.Fatal(err)
	}
	failLater.Store(true)
	value, found, err := table.Get([]byte("b"))
	if err != errRead || found || value != nil {
		t.Fatalf("late selected-block comparator error = (%q,%v,%v)", value, found, err)
	}

	badContents := buildTable(t, []sourceBlock{{payload: []byte{1, 2, 3}}}, [][]byte{[]byte("z")})
	badReader := &tracedReader{data: badContents}
	badTable, err := Open(badReader, int64(len(badContents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	if value, found, err := badTable.Get([]byte("z")); err != storagesstrestartblock.ErrInvalidRestartTable || found || value != nil {
		t.Fatalf("bad selected frame = (%q,%v,%v)", value, found, err)
	}

	deviceReader := &tracedReader{data: buildTable(t, blocks, [][]byte{[]byte("z")})}
	deviceTable, err := Open(deviceReader, int64(len(deviceReader.data)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	deviceReader.err = errRead
	before := len(deviceReader.snapshotReads())
	if value, found, err := deviceTable.Get([]byte("a")); err != errRead || found || value != nil {
		t.Fatalf("candidate device refusal = (%q,%v,%v)", value, found, err)
	}
	if got := len(deviceReader.snapshotReads()) - before; got != 1 {
		t.Fatalf("device refusal reads = %d, want one", got)
	}

	validPayload := encodeBlock(t, nil, 1)
	corruptBytes := buildTable(t, []sourceBlock{{payload: validPayload}}, [][]byte{[]byte("z")})
	corruptBytes[len(validPayload)+1] ^= 1
	corruptReader := &tracedReader{data: corruptBytes}
	corruptTable, err := Open(corruptReader, int64(len(corruptBytes)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	if value, found, err := corruptTable.Get([]byte("z")); err != storagesstblocktrailer.ErrChecksumMismatch || found || value != nil {
		t.Fatalf("corrupt selected frame = (%q,%v,%v)", value, found, err)
	}
}

func TestGetReadsAnEmptySelectedBlockThenReportsMissing(t *testing.T) {
	contents := buildTable(t, []sourceBlock{{payload: encodeBlock(t, nil, 1)}}, [][]byte{[]byte("z")})
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	before := len(reader.snapshotReads())
	value, found, err := table.Get([]byte("a"))
	if err != nil || found || value != nil || len(reader.snapshotReads()) != before+1 {
		t.Fatalf("empty selected block Get = (%q,%v,%v), reads=%v", value, found, err, reader.snapshotReads())
	}
}

func TestGetReturnsDetachedValueAndZeroTableError(t *testing.T) {
	contents := buildTable(t, []sourceBlock{{payload: encodeBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("key"), Value: []byte("value")},
	}, 1)}}, [][]byte{[]byte("key")})
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	value, found, err := table.Get([]byte("key"))
	if err != nil || !found {
		t.Fatalf("Get = (%q,%v,%v)", value, found, err)
	}
	value[0] = 'X'
	again, found, err := table.Get([]byte("key"))
	if err != nil || !found || !bytes.Equal(again, []byte("value")) {
		t.Fatalf("mutated Get result escaped: (%q,%v,%v)", again, found, err)
	}
	if value, found, err := (Table{}).Get([]byte("key")); value != nil || found || err != ErrUnopenedTable {
		t.Fatalf("zero table Get = (%q,%v,%v)", value, found, err)
	}
}

type countingReaderAt struct {
	io.ReaderAt
	mu    sync.Mutex
	calls int
}

func (reader *countingReaderAt) ReadAt(destination []byte, offset int64) (int, error) {
	reader.mu.Lock()
	reader.calls++
	reader.mu.Unlock()
	return reader.ReaderAt.ReadAt(destination, offset)
}

func TestOpenRefusesMissingComparatorBeforeIOAndZeroTableIsTyped(t *testing.T) {
	reader := &tracedReader{}
	if table, err := Open(reader, 100, nil); table.reader != nil || err != storagesstindexsearch.ErrMissingComparator || len(reader.snapshotReads()) != 0 {
		t.Fatalf("missing comparator open = %+v, %v, reads=%v", table, err, reader.snapshotReads())
	}
	if block, found, err := (Table{}).SeekBlock([]byte("x")); block.EntryCount() != 0 || found || err != ErrUnopenedTable {
		t.Fatalf("zero table seek = count %d, found %v, err %v", block.EntryCount(), found, err)
	}
}

func TestOpenEmptyIndexAndNoCandidateRead(t *testing.T) {
	contents := buildTable(t, nil, nil)
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	before := len(reader.snapshotReads())
	block, found, err := table.SeekBlock([]byte("any"))
	if err != nil || found || block.EntryCount() != 0 || len(reader.snapshotReads()) != before {
		t.Fatalf("empty index seek = count %d, found %v, err %v, reads %v", block.EntryCount(), found, err, reader.snapshotReads())
	}
}

func TestSeekUsesDescendingComparator(t *testing.T) {
	blocks := []sourceBlock{
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("z-item"), Value: []byte("Z")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("m-item"), Value: []byte("M")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a-item"), Value: []byte("A")}}, 1)},
	}
	contents := buildTable(t, blocks, [][]byte{[]byte("z"), []byte("m"), []byte("a")})
	reader := &tracedReader{data: contents}
	descending := func(left, right []byte) (int, error) { return bytes.Compare(right, left), nil }
	table, err := Open(reader, int64(len(contents)), descending)
	if err != nil {
		t.Fatal(err)
	}
	block, found, err := table.SeekBlock([]byte("n"))
	entry, ok := block.Cursor().Next()
	if err != nil || !found || !ok || !bytes.Equal(entry.Value, []byte("M")) {
		t.Fatalf("descending candidate = %+v, found=%v, err=%v", entry, found, err)
	}
}

func TestOpenAndSeekAllowDataExtentGaps(t *testing.T) {
	blocks := []sourceBlock{
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("first"), Value: []byte("one")}}, 1)},
		{payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("second"), Value: []byte("two")}}, 1)},
	}
	contents := buildTableWithGap(t, blocks, [][]byte{[]byte("a"), []byte("z")}, 11)
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	block, found, err := table.SeekBlock([]byte("z"))
	entry, ok := block.Cursor().Next()
	if err != nil || !found || !ok || !bytes.Equal(entry.Value, []byte("two")) {
		t.Fatalf("gapped data candidate = %+v, found=%v, err=%v", entry, found, err)
	}
}

func TestOpenRejectsComparatorKeyDomainError(t *testing.T) {
	blocks := []sourceBlock{{payload: encodeBlock(t, nil, 1)}}
	contents := buildTable(t, blocks, [][]byte{[]byte("bad")})
	reader := &tracedReader{data: contents}
	compare := func(left, right []byte) (int, error) {
		if bytes.Equal(left, []byte("bad")) {
			return 0, errRead
		}
		return bytes.Compare(left, right), nil
	}
	if table, err := Open(reader, int64(len(contents)), compare); err != errRead || table.reader != nil || len(reader.snapshotReads()) != 2 {
		t.Fatalf("invalid separator open = reader %v, err %v, reads=%v", table.reader, err, reader.snapshotReads())
	}
}

func TestOpenRejectsDuplicateOrReversedSeparators(t *testing.T) {
	blocks := []sourceBlock{{key: []byte("a"), payload: encodeBlock(t, nil, 1)}, {key: []byte("b"), payload: encodeBlock(t, nil, 1)}}
	for _, keys := range [][][]byte{{[]byte("a"), []byte("a")}, {[]byte("b"), []byte("a")}} {
		reader := &tracedReader{data: buildTable(t, blocks, keys)}
		if table, err := Open(reader, int64(len(reader.data)), bytesComparator); err != storagesstindexsearch.ErrUnorderedKeys || table.reader != nil {
			t.Fatalf("unordered separators open = reader %v, err %v", table.reader, err)
		}
	}
}

func TestSeekChosenMalformedBlockPreservesRestartError(t *testing.T) {
	blocks := []sourceBlock{{key: []byte("a"), payload: []byte{1, 2, 3}}}
	contents := buildTable(t, blocks, [][]byte{[]byte("a")})
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	block, found, err := table.SeekBlock([]byte("a"))
	if err != storagesstrestartblock.ErrInvalidRestartTable || found || block.EntryCount() != 0 {
		t.Fatalf("malformed selected block = count %d, found %v, err %v", block.EntryCount(), found, err)
	}
}

func TestOpenAndSeekPreserveDeviceAndQueryErrors(t *testing.T) {
	failedReader := &tracedReader{err: errRead}
	if table, err := Open(failedReader, 100, bytesComparator); table.reader != nil || err != errRead || len(failedReader.snapshotReads()) != 1 {
		t.Fatalf("device failure = reader %v, err %v, reads %v", table.reader, err, failedReader.snapshotReads())
	}
	blocks := []sourceBlock{{payload: encodeBlock(t, nil, 1)}}
	reader := &tracedReader{data: buildTable(t, blocks, [][]byte{[]byte("a")})}
	compare := func(left, right []byte) (int, error) {
		if bytes.Equal(left, []byte("invalid")) || bytes.Equal(right, []byte("invalid")) {
			return 0, errRead
		}
		return bytes.Compare(left, right), nil
	}
	table, err := Open(reader, int64(len(reader.data)), compare)
	if err != nil {
		t.Fatal(err)
	}
	before := len(reader.snapshotReads())
	block, found, err := table.SeekBlock([]byte("invalid"))
	if err != errRead || found || block.EntryCount() != 0 || len(reader.snapshotReads()) != before {
		t.Fatalf("query comparator failure = count %d, found %v, err %v, reads %v", block.EntryCount(), found, err, reader.snapshotReads())
	}
}

func TestConcurrentQueriesReadOnlySelectedBlocks(t *testing.T) {
	blocks := []sourceBlock{
		{key: []byte("a"), payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a"), Value: []byte("A")}}, 1)},
		{key: []byte("z"), payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("z"), Value: []byte("Z")}}, 1)},
	}
	contents := buildTable(t, blocks, [][]byte{[]byte("a"), []byte("z")})
	reader := &tracedReader{data: contents}
	table, err := Open(reader, int64(len(contents)), bytesComparator)
	if err != nil {
		t.Fatal(err)
	}
	before := len(reader.snapshotReads())
	var group sync.WaitGroup
	for i := 0; i < 16; i++ {
		group.Add(1)
		go func(i int) {
			defer group.Done()
			query := []byte("b")
			if i%2 == 0 {
				query = []byte("zz")
			}
			_, _, err := table.Get(query)
			if err != nil {
				t.Errorf("concurrent seek: %v", err)
			}
		}(i)
	}
	group.Wait()
	after := reader.snapshotReads()
	if len(after)-before != 8 {
		t.Fatalf("concurrent candidate reads = %d, want 8", len(after)-before)
	}
}

func FuzzSeekBlock(F *testing.F) {
	F.Add([]byte("b"))
	F.Add([]byte("zz"))
	F.Fuzz(func(t *testing.T, query []byte) {
		if len(query) > 256 {
			t.Skip()
		}
		blocks := []sourceBlock{{key: []byte("a"), payload: encodeBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a"), Value: []byte("v")}}, 1)}}
		contents := buildTable(t, blocks, [][]byte{[]byte("a")})
		reader := &tracedReader{data: contents}
		table, err := Open(reader, int64(len(contents)), bytesComparator)
		if err != nil {
			t.Fatal(err)
		}
		_, found, err := table.SeekBlock(query)
		if err != nil {
			t.Fatal(err)
		}
		if found != (bytes.Compare([]byte("a"), query) >= 0) {
			t.Fatalf("candidate = %v for query %q", found, query)
		}
	})
}

func FuzzGet(F *testing.F) {
	F.Add([]byte("a"))
	F.Add([]byte("b"))
	F.Add([]byte("c"))
	F.Add([]byte("z"))
	F.Fuzz(func(t *testing.T, query []byte) {
		if len(query) > 256 {
			t.Skip()
		}
		entries := []storagesstrestartblock.Entry{{Key: []byte("a"), Value: []byte("one")}, {Key: []byte("c"), Value: []byte("three")}, {Key: []byte("e"), Value: []byte{}}}
		contents := buildTable(t, []sourceBlock{{payload: encodeBlock(t, entries, 2)}}, [][]byte{[]byte("e")})
		reader := &tracedReader{data: contents}
		table, err := Open(reader, int64(len(contents)), bytesComparator)
		if err != nil {
			t.Fatal(err)
		}
		value, found, err := table.Get(query)
		if err != nil {
			t.Fatal(err)
		}
		var want []byte
		wantFound := false
		for _, entry := range entries {
			if bytes.Equal(entry.Key, query) {
				want = entry.Value
				wantFound = true
				break
			}
		}
		if found != wantFound || (found && !bytes.Equal(value, want)) || (!found && value != nil) {
			t.Fatalf("Get(%x) = (%x,%v), want (%x,%v)", query, value, found, want, wantFound)
		}
	})
}

var bytesComparator storagesstindexsearch.Comparator = func(left, right []byte) (int, error) {
	return bytes.Compare(left, right), nil
}
