// Package storagessttableassemble builds one bounded, uncompressed LevelDB
// table in memory from a strict stream of internal-key entries.
package storagessttableassemble

import (
	"errors"
	"fmt"
	"math"
	"reflect"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
)

var (
	ErrNilSource            = errors.New("SST table assembler: source is nil")
	ErrInvalidLimits        = errors.New("SST table assembler: invalid limits")
	ErrEntryLimit           = errors.New("SST table assembler: entry limit exceeded")
	ErrTableTooLarge        = errors.New("SST table assembler: table byte limit exceeded")
	ErrTooManyDataBlocks    = errors.New("SST table assembler: index entry limit exceeded")
	ErrEntryTooLarge        = errors.New("SST table assembler: one entry does not fit a data block")
	ErrIndexTooLarge        = errors.New("SST table assembler: index block exceeds its bound")
	ErrUnorderedInternalKey = errors.New("SST table assembler: internal keys are not strictly increasing")
	ErrSequenceBeyondCutoff = errors.New("SST table assembler: entry sequence exceeds flush cutoff")
)

const minCanonicalTableBytes uint64 = 74 // two empty 8-byte blocks with trailers plus the 48-byte footer

// EntrySource is one pull-based stream. Entry bytes are borrowed until the
// next call; a source error terminates assembly and returns no file bytes.
// The existing no-error merge Cursor can be adapted with a small wrapper.
type EntrySource interface {
	Next() (storagelsmversionedmemtable.Entry, bool, error)
}

// Limits bound final file bytes, total entries, entries per data block, and
// restart interval. All values must be positive; block entries may not exceed
// the lower restart-block profile's hard bound.
type Limits struct {
	MaxTableBytes       uint64
	MaxEntries          uint64
	MaxDataBlockEntries int
	RestartInterval     int
}

// Receipt describes a complete assembled file. Failure returns its zero value
// together with a nil byte slice, even when the source or a lower codec fails.
type Receipt struct {
	EntryCount     uint64
	DataBlockCount uint64
	FileBytes      uint64
}

// Assemble consumes source once and returns a complete filter-free SST file.
// It retains every supplied version and tombstone, validates strict internal
// key order and the flush sequence cutoff, and publishes no partial bytes.
// Data block boundaries are deterministic by MaxDataBlockEntries and by the
// lower builder's hard byte/entry bounds. The index separator is each data
// block's exact final internal key, a valid non-shortened separator.
func Assemble(source EntrySource, cutoff uint64, limits Limits) ([]byte, Receipt, error) {
	if absentSource(source) {
		return nil, Receipt{}, ErrNilSource
	}
	if limits.MaxTableBytes == 0 || limits.MaxEntries == 0 || limits.MaxDataBlockEntries < 1 || limits.MaxDataBlockEntries > storagesstrestartblock.MaxEntries || limits.RestartInterval < 1 || limits.RestartInterval > storagesstrestartblock.MaxRestartInterval {
		return nil, Receipt{}, ErrInvalidLimits
	}
	maxInt := uint64(^uint(0) >> 1)
	if limits.MaxTableBytes > maxInt || limits.MaxTableBytes > math.MaxInt64 {
		return nil, Receipt{}, ErrInvalidLimits
	}
	if limits.MaxTableBytes < minCanonicalTableBytes {
		return nil, Receipt{}, ErrTableTooLarge
	}
	if cutoff > storageleveldbinternalkey.MaxSequence {
		return nil, Receipt{}, storageleveldbinternalkey.ErrSequence
	}

	dataBuilder, err := storagesstrestartblock.NewBuilder(limits.RestartInterval)
	if err != nil {
		return nil, Receipt{}, err
	}
	indexBuilder, err := storagesstrestartblock.NewBuilder(1)
	if err != nil {
		return nil, Receipt{}, err
	}
	metaindexBuilder, err := storagesstrestartblock.NewBuilder(1)
	if err != nil {
		return nil, Receipt{}, err
	}

	chunks := make([][]byte, 0)
	var totalBytes uint64
	var receipt Receipt
	dataEntries := 0
	var previousKey []byte
	indexEntries := 0

	appendChunk := func(chunk []byte) error {
		if uint64(len(chunk)) > limits.MaxTableBytes-totalBytes {
			return ErrTableTooLarge
		}
		totalBytes += uint64(len(chunk))
		chunks = append(chunks, chunk)
		return nil
	}
	flushData := func() error {
		if dataEntries == 0 {
			return nil
		}
		if indexEntries >= storagesstrestartblock.MaxEntries {
			return ErrTooManyDataBlocks
		}
		payload := dataBuilder.Snapshot()
		framed, err := storagesstblocktrailer.Encode(payload)
		if err != nil {
			return err
		}
		handle := storagesstblockhandle.Handle{Offset: totalBytes, Size: uint64(len(payload))}
		handleBytes, err := storagesstblockhandle.Encode(handle)
		if err != nil {
			return err
		}
		if err := indexBuilder.Add(storagesstrestartblock.Entry{Key: previousKey, Value: handleBytes}); err != nil {
			return fmt.Errorf("%w: %v", ErrIndexTooLarge, err)
		}
		if err := appendChunk(framed); err != nil {
			return err
		}
		indexEntries++
		receipt.DataBlockCount++
		dataBuilder, err = storagesstrestartblock.NewBuilder(limits.RestartInterval)
		if err != nil {
			return err
		}
		dataEntries = 0
		return nil
	}

	for {
		entry, ok, sourceErr := source.Next()
		if sourceErr != nil {
			return nil, Receipt{}, sourceErr
		}
		if !ok {
			break
		}
		if receipt.EntryCount >= limits.MaxEntries {
			return nil, Receipt{}, ErrEntryLimit
		}
		parsed, err := storageleveldbinternalkey.Parse(entry.InternalKey)
		if err != nil {
			return nil, Receipt{}, err
		}
		if parsed.Sequence > cutoff {
			return nil, Receipt{}, ErrSequenceBeyondCutoff
		}
		if previousKey != nil {
			order, err := storageleveldbinternalkey.Compare(previousKey, entry.InternalKey)
			if err != nil {
				return nil, Receipt{}, err
			}
			if order >= 0 {
				return nil, Receipt{}, ErrUnorderedInternalKey
			}
		}

		if dataEntries >= limits.MaxDataBlockEntries {
			if err := flushData(); err != nil {
				return nil, Receipt{}, err
			}
		}
		addErr := dataBuilder.Add(storagesstrestartblock.Entry{Key: entry.InternalKey, Value: entry.Value})
		if errors.Is(addErr, storagesstrestartblock.ErrBlockTooLarge) || errors.Is(addErr, storagesstrestartblock.ErrTooManyEntries) {
			if dataEntries == 0 {
				return nil, Receipt{}, fmt.Errorf("%w: %v", ErrEntryTooLarge, addErr)
			}
			if err := flushData(); err != nil {
				return nil, Receipt{}, err
			}
			addErr = dataBuilder.Add(storagesstrestartblock.Entry{Key: entry.InternalKey, Value: entry.Value})
			if errors.Is(addErr, storagesstrestartblock.ErrBlockTooLarge) || errors.Is(addErr, storagesstrestartblock.ErrTooManyEntries) {
				return nil, Receipt{}, fmt.Errorf("%w: %v", ErrEntryTooLarge, addErr)
			}
		}
		if addErr != nil {
			return nil, Receipt{}, addErr
		}
		dataEntries++
		previousKey = append(previousKey[:0], entry.InternalKey...)
		receipt.EntryCount++
	}
	if err := flushData(); err != nil {
		return nil, Receipt{}, err
	}

	metaPayload := metaindexBuilder.Snapshot()
	metaFrame, err := storagesstblocktrailer.Encode(metaPayload)
	if err != nil {
		return nil, Receipt{}, err
	}
	metaHandle := blockHandle(totalBytes, len(metaPayload))
	if err := appendChunk(metaFrame); err != nil {
		return nil, Receipt{}, err
	}
	indexPayload := indexBuilder.Snapshot()
	indexFrame, err := storagesstblocktrailer.Encode(indexPayload)
	if err != nil {
		return nil, Receipt{}, err
	}
	indexHandle := blockHandle(totalBytes, len(indexPayload))
	if err := appendChunk(indexFrame); err != nil {
		return nil, Receipt{}, err
	}
	footer, err := storagessttablefooter.Encode(storagessttablefooter.Footer{Metaindex: metaHandle, Index: indexHandle})
	if err != nil {
		return nil, Receipt{}, err
	}
	if err := appendChunk(footer); err != nil {
		return nil, Receipt{}, err
	}

	file := make([]byte, int(totalBytes))
	position := 0
	for _, chunk := range chunks {
		position += copy(file[position:], chunk)
	}
	receipt.FileBytes = totalBytes
	return file, receipt, nil
}

func blockHandle(offset uint64, size int) storagesstblockhandle.Handle {
	return storagesstblockhandle.Handle{Offset: offset, Size: uint64(size)}
}

func absentSource(source EntrySource) bool {
	if source == nil {
		return true
	}
	value := reflect.ValueOf(source)
	switch value.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return value.IsNil()
	default:
		return false
	}
}
