package storagessttableassemble

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"sort"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstindexcoverage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-coverage"
	storagesstopendatablock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-data-block"
	storagesstopendindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-index"
	storagesstreadtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

type sliceSource struct {
	entries []storagelsmversionedmemtable.Entry
	index   int
	err     error
}

func (source *sliceSource) Next() (storagelsmversionedmemtable.Entry, bool, error) {
	if source.index == len(source.entries) {
		return storagelsmversionedmemtable.Entry{}, false, source.err
	}
	entry := source.entries[source.index]
	source.index++
	return entry, true, nil
}

func encodedEntry(t *testing.T, user string, sequence uint64, kind storageleveldbinternalkey.Kind, value string) storagelsmversionedmemtable.Entry {
	t.Helper()
	key, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte(user), Sequence: sequence, Kind: kind})
	if err != nil {
		t.Fatal(err)
	}
	return storagelsmversionedmemtable.Entry{InternalKey: key, Value: []byte(value)}
}

func standardLimits() Limits {
	return Limits{MaxTableBytes: 8 << 20, MaxEntries: 100_000, MaxDataBlockEntries: 64, RestartInterval: 16}
}

func compareInternal(left, right []byte) (int, error) {
	return storageleveldbinternalkey.Compare(left, right)
}

func TestAssembleCanonicalSmallestEmptyTable(t *testing.T) {
	data, receipt, err := Assemble(&sliceSource{}, 0, standardLimits())
	if err != nil {
		t.Fatal(err)
	}
	if receipt.EntryCount != 0 || receipt.DataBlockCount != 0 || receipt.FileBytes != 74 || len(data) != 74 {
		t.Fatalf("empty receipt=%+v bytes=%d, want canonical 74-byte SST", receipt, len(data))
	}
	index, err := storagesstopendindex.Open(bytes.NewReader(data), int64(len(data)))
	if err != nil {
		t.Fatal(err)
	}
	if len(index.Entries) != 0 || index.Directory.Metaindex.Length != 13 || index.Directory.Index.Length != 13 {
		t.Fatalf("empty index directory=%+v entries=%d", index.Directory, len(index.Entries))
	}
	if _, err := storagesstreadtable.Open(bytes.NewReader(data), int64(len(data)), compareInternal); err != nil {
		t.Fatalf("table reader rejected empty table: %v", err)
	}
}

func TestAssembleRetainsVersionsTombstonesAndExactLastKeySeparators(t *testing.T) {
	entries := []storagelsmversionedmemtable.Entry{
		encodedEntry(t, "a", 9, storageleveldbinternalkey.Value, "new"),
		encodedEntry(t, "a", 9, storageleveldbinternalkey.Deletion, ""),
		encodedEntry(t, "a", 4, storageleveldbinternalkey.Value, "old"),
		encodedEntry(t, "b", storageleveldbinternalkey.MaxSequence, storageleveldbinternalkey.Deletion, ""),
		encodedEntry(t, "z", 1, storageleveldbinternalkey.Value, "tail"),
	}
	data, receipt, err := Assemble(&sliceSource{entries: entries}, storageleveldbinternalkey.MaxSequence, Limits{
		MaxTableBytes: 1 << 20, MaxEntries: 5, MaxDataBlockEntries: 2, RestartInterval: 2,
	})
	if err != nil {
		t.Fatal(err)
	}
	if receipt.EntryCount != uint64(len(entries)) || receipt.DataBlockCount != 3 || int(receipt.FileBytes) != len(data) {
		t.Fatalf("receipt=%+v bytes=%d", receipt, len(data))
	}
	reader := bytes.NewReader(data)
	if err := storagesstindexcoverage.Verify(reader, int64(len(data)), compareInternal); err != nil {
		t.Fatalf("coverage verification: %v", err)
	}
	index, err := storagesstopendindex.Open(reader, int64(len(data)))
	if err != nil {
		t.Fatal(err)
	}
	if len(index.Entries) != 3 {
		t.Fatalf("index entries=%d, want 3", len(index.Entries))
	}
	var readback []storagelsmversionedmemtable.Entry
	for _, indexed := range index.Entries {
		handle := storagesstblockhandle.Handle{Offset: uint64(indexed.Extent.Offset), Size: uint64(indexed.Extent.Length) - 5}
		block, err := storagesstopendatablock.Open(reader, handle, index.Directory.Metaindex.Offset)
		if err != nil {
			t.Fatal(err)
		}
		cursor := block.Cursor()
		for {
			entry, ok := cursor.Next()
			if !ok {
				break
			}
			readback = append(readback, storagelsmversionedmemtable.Entry{InternalKey: entry.Key, Value: entry.Value})
		}
		last := readback[len(readback)-1].InternalKey
		if !bytes.Equal(indexed.Key, last) {
			t.Fatalf("separator %x != exact block last key %x", indexed.Key, last)
		}
	}
	for position := 1; position < len(index.Entries); position++ {
		previous := index.Entries[position-1].Extent
		current := index.Entries[position].Extent
		if previous.End != current.Offset {
			t.Fatalf("data extents have gap: previous=%+v current=%+v", previous, current)
		}
	}
	if len(index.Entries) > 0 && index.Entries[len(index.Entries)-1].Extent.End != index.Directory.Metaindex.Offset {
		t.Fatal("last data extent does not end at metaindex")
	}
	if len(readback) != len(entries) {
		t.Fatalf("readback entries=%d want=%d", len(readback), len(entries))
	}
	for index := range entries {
		if !bytes.Equal(readback[index].InternalKey, entries[index].InternalKey) || !bytes.Equal(readback[index].Value, entries[index].Value) {
			t.Fatalf("entry[%d]=%+v want %+v", index, readback[index], entries[index])
		}
	}
	table, err := storagesstreadtable.Open(reader, int64(len(data)), compareInternal)
	if err != nil {
		t.Fatal(err)
	}
	for _, entry := range entries {
		found, ok, err := table.LowerBound(entry.InternalKey)
		if err != nil || !ok || !bytes.Equal(found.Key, entry.InternalKey) || !bytes.Equal(found.Value, entry.Value) {
			t.Fatalf("LowerBound(%x)=(%+v,%v,%v)", entry.InternalKey, found, ok, err)
		}
	}
}

func TestAssembleReturnsNoPartialBytesOnSourceAndValidationErrors(t *testing.T) {
	sourceErr := errors.New("source failed")
	for name, source := range map[string]*sliceSource{
		"source failure": {entries: []storagelsmversionedmemtable.Entry{encodedEntry(t, "a", 1, storageleveldbinternalkey.Value, "x")}, err: sourceErr},
		"unsorted":       {entries: []storagelsmversionedmemtable.Entry{encodedEntry(t, "b", 1, storageleveldbinternalkey.Value, "x"), encodedEntry(t, "a", 1, storageleveldbinternalkey.Value, "y")}},
		"duplicate":      {entries: []storagelsmversionedmemtable.Entry{encodedEntry(t, "a", 1, storageleveldbinternalkey.Value, "x"), encodedEntry(t, "a", 1, storageleveldbinternalkey.Value, "x")}},
		"beyond cutoff":  {entries: []storagelsmversionedmemtable.Entry{encodedEntry(t, "a", 2, storageleveldbinternalkey.Value, "x")}},
	} {
		t.Run(name, func(t *testing.T) {
			cutoff := uint64(1)
			if name == "source failure" || name == "unsorted" || name == "duplicate" {
				cutoff = 1
			}
			data, receipt, err := Assemble(source, cutoff, standardLimits())
			if err == nil || data != nil || receipt != (Receipt{}) {
				t.Fatalf("Assemble returned bytes=%d receipt=%+v err=%v", len(data), receipt, err)
			}
			if name == "source failure" && err != sourceErr {
				t.Fatalf("source error=%v, want exact %v", err, sourceErr)
			}
		})
	}
}

func TestAssembleRejectsNilSourceAndArchitectureOversizeBeforeRead(t *testing.T) {
	var typedNil *sliceSource
	for _, source := range []EntrySource{nil, typedNil} {
		if data, receipt, err := Assemble(source, 0, standardLimits()); !errors.Is(err, ErrNilSource) || data != nil || receipt != (Receipt{}) {
			t.Fatalf("nil source bytes=%d receipt=%+v err=%v", len(data), receipt, err)
		}
	}
	tooLarge := &sliceSource{entries: []storagelsmversionedmemtable.Entry{encodedEntry(t, "not-read", 0, storageleveldbinternalkey.Value, "")}}
	limits := standardLimits()
	limits.MaxTableBytes = ^uint64(0)
	if data, receipt, err := Assemble(tooLarge, 0, limits); !errors.Is(err, ErrInvalidLimits) || data != nil || receipt != (Receipt{}) || tooLarge.index != 0 {
		t.Fatalf("oversized table limit bytes=%d receipt=%+v err=%v source-read=%d", len(data), receipt, err, tooLarge.index)
	}
}

func TestAssembleBoundsIndexPayloadWithLongBlockSeparators(t *testing.T) {
	first, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: bytes.Repeat([]byte{'a'}, 600_000), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	second, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: bytes.Repeat([]byte{'b'}, 600_000), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	entries := []storagelsmversionedmemtable.Entry{{InternalKey: first}, {InternalKey: second}}
	limits := Limits{MaxTableBytes: 4 << 20, MaxEntries: 2, MaxDataBlockEntries: 1, RestartInterval: 1}
	if data, receipt, err := Assemble(&sliceSource{entries: entries}, 1, limits); !errors.Is(err, ErrIndexTooLarge) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("oversize index bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
}

func TestAssembleRefusesOneEntryBeyondConfiguredEntryLimit(t *testing.T) {
	entries := []storagelsmversionedmemtable.Entry{
		encodedEntry(t, "a", 2, storageleveldbinternalkey.Value, "first"),
		encodedEntry(t, "b", 1, storageleveldbinternalkey.Value, "extra"),
	}
	source := &sliceSource{entries: entries}
	limits := standardLimits()
	limits.MaxEntries = 1
	if data, receipt, err := Assemble(source, 2, limits); !errors.Is(err, ErrEntryLimit) || data != nil || receipt != (Receipt{}) || source.index != 2 {
		t.Fatalf("entry limit bytes=%d receipt=%+v err=%v pulled=%d", len(data), receipt, err, source.index)
	}
}

func TestAssembleOversizeFollowingPrefixWithholdsAllBytes(t *testing.T) {
	first := encodedEntry(t, "a", 2, storageleveldbinternalkey.Value, "valid prefix")
	second, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: bytes.Repeat([]byte{'z'}, storagesstrestartblock.MaxBlockBytes), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	if data, receipt, err := Assemble(&sliceSource{entries: []storagelsmversionedmemtable.Entry{first, {InternalKey: second}}}, 2, standardLimits()); !errors.Is(err, ErrEntryTooLarge) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("oversize after prefix bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
}

func TestAssembleRefusesWrongKindInvalidLimitsOversizeAndTableCap(t *testing.T) {
	wrongKind := append([]byte("key"), make([]byte, 8)...)
	wrongKind[len(wrongKind)-8] = 2
	if data, receipt, err := Assemble(&sliceSource{entries: []storagelsmversionedmemtable.Entry{{InternalKey: wrongKind}}}, 1, standardLimits()); !errors.Is(err, storageleveldbinternalkey.ErrKind) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("wrong kind bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
	if data, receipt, err := Assemble(&sliceSource{}, 1, Limits{}); !errors.Is(err, ErrInvalidLimits) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("invalid limits bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
	if data, receipt, err := Assemble(&sliceSource{}, storageleveldbinternalkey.MaxSequence+1, standardLimits()); !errors.Is(err, storageleveldbinternalkey.ErrSequence) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("invalid cutoff bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
	large, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: bytes.Repeat([]byte{'k'}, storagesstrestartblock.MaxBlockBytes), Sequence: 1, Kind: storageleveldbinternalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	if data, receipt, err := Assemble(&sliceSource{entries: []storagelsmversionedmemtable.Entry{{InternalKey: large}}}, 1, standardLimits()); !errors.Is(err, ErrEntryTooLarge) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("oversized singleton bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
	limits := standardLimits()
	limits.MaxTableBytes = 73
	emptySource := &sliceSource{entries: []storagelsmversionedmemtable.Entry{encodedEntry(t, "unread", 0, storageleveldbinternalkey.Value, "")}}
	if data, receipt, err := Assemble(emptySource, 0, limits); !errors.Is(err, ErrTableTooLarge) || data != nil || receipt != (Receipt{}) || emptySource.index != 0 {
		t.Fatalf("table cap bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
	limits.MaxTableBytes = 80
	if data, receipt, err := Assemble(&sliceSource{entries: []storagelsmversionedmemtable.Entry{encodedEntry(t, "a", 0, storageleveldbinternalkey.Value, "v")}}, 0, limits); !errors.Is(err, ErrTableTooLarge) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("post-data table cap bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
}

func TestAssembleStopsAtConservativeIndexEntryCap(t *testing.T) {
	count := storagesstrestartblock.MaxEntries + 1
	entries := make([]storagelsmversionedmemtable.Entry, count)
	for index := range entries {
		var user [4]byte
		binary.BigEndian.PutUint32(user[:], uint32(index))
		key, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: user[:], Sequence: 1, Kind: storageleveldbinternalkey.Value})
		if err != nil {
			t.Fatal(err)
		}
		entries[index] = storagelsmversionedmemtable.Entry{InternalKey: key, Value: []byte("v")}
	}
	limits := Limits{MaxTableBytes: 8 << 20, MaxEntries: uint64(count), MaxDataBlockEntries: 1, RestartInterval: 1}
	if data, receipt, err := Assemble(&sliceSource{entries: entries}, 1, limits); !errors.Is(err, ErrTooManyDataBlocks) || data != nil || receipt != (Receipt{}) {
		t.Fatalf("index cap bytes=%d receipt=%+v err=%v", len(data), receipt, err)
	}
}

func FuzzAssembleSortedInternalKeysRoundTrip(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte("leveldb tombstones and versions"))
	f.Add([]byte{0, 255, 2, 7, 3, 1, 9, 8})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 32 {
			raw = raw[:32]
		}
		entries := make([]storagelsmversionedmemtable.Entry, len(raw))
		for index, marker := range raw {
			kind := storageleveldbinternalkey.Value
			value := []byte{marker, byte(index)}
			if index%3 == 1 {
				kind = storageleveldbinternalkey.Deletion
				value = nil
			}
			entries[index] = encodedEntry(t, string([]byte{marker}), uint64(len(raw)-index), kind, string(value))
		}
		sort.Slice(entries, func(left, right int) bool {
			order, err := storageleveldbinternalkey.Compare(entries[left].InternalKey, entries[right].InternalKey)
			if err != nil {
				t.Fatalf("valid generated key compare: %v", err)
			}
			return order < 0
		})
		fileBytes, receipt, err := Assemble(&sliceSource{entries: entries}, storageleveldbinternalkey.MaxSequence, Limits{
			MaxTableBytes: 1 << 20, MaxEntries: 32, MaxDataBlockEntries: 4, RestartInterval: 3,
		})
		if err != nil {
			t.Fatal(err)
		}
		if receipt.EntryCount != uint64(len(entries)) || receipt.FileBytes != uint64(len(fileBytes)) {
			t.Fatalf("receipt=%+v bytes=%d", receipt, len(fileBytes))
		}
		reader := bytes.NewReader(fileBytes)
		index, err := storagesstopendindex.Open(reader, int64(len(fileBytes)))
		if err != nil {
			t.Fatal(err)
		}
		var readback []storagelsmversionedmemtable.Entry
		for _, indexed := range index.Entries {
			handle := storagesstblockhandle.Handle{Offset: uint64(indexed.Extent.Offset), Size: uint64(indexed.Extent.Length) - 5}
			block, err := storagesstopendatablock.Open(reader, handle, index.Directory.Metaindex.Offset)
			if err != nil {
				t.Fatal(err)
			}
			cursor := block.Cursor()
			for {
				entry, ok := cursor.Next()
				if !ok {
					break
				}
				readback = append(readback, storagelsmversionedmemtable.Entry{InternalKey: entry.Key, Value: entry.Value})
			}
			if len(readback) == 0 || !bytes.Equal(indexed.Key, readback[len(readback)-1].InternalKey) {
				t.Fatalf("index separator %x does not equal block last key", indexed.Key)
			}
		}
		if len(readback) != len(entries) {
			t.Fatalf("readback=%d entries=%d", len(readback), len(entries))
		}
		for index := range entries {
			if !bytes.Equal(readback[index].InternalKey, entries[index].InternalKey) || !bytes.Equal(readback[index].Value, entries[index].Value) {
				t.Fatalf("entry %s mismatch", fmt.Sprint(index))
			}
		}
	})
}
