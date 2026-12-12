// Package storageleveldbflushversionedit plans the metadata edit that commits
// a sealed flush and advances LevelDB's live WAL and scalar counters.
package storageleveldbflushversionedit

import (
	"bytes"
	"errors"
	"math"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

var (
	ErrInvalidPriorCounters = errors.New("flush VersionEdit: invalid prior persisted counters")
	ErrInvalidWALState      = errors.New("flush VersionEdit: active WAL violates persisted state")
	ErrInvalidFileCursor    = errors.New("flush VersionEdit: current file cursor is stale or excludes an allocated name")
	ErrInvalidSequenceState = errors.New("flush VersionEdit: active sequence is below required history")
	ErrSequenceOutOfRange   = errors.New("flush VersionEdit: sequence is outside LevelDB's range")
	ErrUnexpectedTable      = errors.New("flush VersionEdit: table metadata supplied for an empty flush")
	ErrMissingTable         = errors.New("flush VersionEdit: nonempty table metadata is required")
	ErrTableFileTooLarge    = errors.New("flush VersionEdit: table file exceeds signed reader size")
	ErrInvalidTableBounds   = errors.New("flush VersionEdit: table internal-key bounds are invalid")
	ErrTableSequenceBeyond  = errors.New("flush VersionEdit: table bound exceeds flush cutoff")
)

// TableInfo describes the already published table produced by one sealed
// flush. Keys are complete LevelDB internal-key bytes, not user keys.
type TableInfo struct {
	Number              uint64
	FileSize            uint64
	SmallestInternalKey []byte
	LargestInternalKey  []byte
}

// Input combines the latest durable counters with one serialized live DB
// snapshot. Prior must be the finished counters from its current MANIFEST;
// ActiveWAL and NextFileNumber come from the same owner after WAL preparation;
// FlushCutoff and table bounds come from the sealed input and its assembler;
// ActiveSequence is sampled from the live writer at metadata-commit time.
// HasTable is false for an empty sealed input and then Table must be zero.
// Table.Number comes from the successful reservation/write receipt; it is not
// inferred by comparing against Prior.NextFileNumber, which may have advanced
// after that table number was reserved.
type Input struct {
	Prior          storageleveldbversionscalars.Counters
	ActiveWAL      uint64
	ActiveSequence uint64
	FlushCutoff    uint64
	NextFileNumber uint64
	HasTable       bool
	Table          TableInfo
}

// Plan contains a detached structured edit and its canonical raw VersionEdit
// record. Record is unframed; manifest log fragmentation and durable append are
// separate operations. The owner must prove complete WAL coverage before using
// this edit to make any older WAL eligible for retirement.
type Plan struct {
	Edit   storageleveldbversionedit.Edit
	Record []byte
}

// Compose validates the scalar and optional table summaries, then encodes one
// canonical flush VersionEdit. It performs no filesystem or allocator effects.
// The caller must serialize it with the database owner; validation cannot
// attest fabricated histories or table bytes.
func Compose(input Input, maxRecordBytes int, maxFieldBytes uint32) (Plan, error) {
	if input.Prior.NextFileNumber == 0 {
		return Plan{}, ErrInvalidPriorCounters
	}
	if input.NextFileNumber < input.Prior.NextFileNumber {
		return Plan{}, ErrInvalidFileCursor
	}
	if input.ActiveWAL == 0 || input.ActiveWAL < input.Prior.LogNumber || input.ActiveWAL >= input.NextFileNumber {
		return Plan{}, ErrInvalidWALState
	}
	if input.HasTable && input.NextFileNumber <= input.Table.Number {
		return Plan{}, ErrInvalidFileCursor
	}
	if input.ActiveSequence > storageleveldbinternalkey.MaxSequence || input.FlushCutoff > storageleveldbinternalkey.MaxSequence || input.Prior.LastSequence > storageleveldbinternalkey.MaxSequence {
		return Plan{}, ErrSequenceOutOfRange
	}
	if input.ActiveSequence < input.FlushCutoff || input.ActiveSequence < input.Prior.LastSequence {
		return Plan{}, ErrInvalidSequenceState
	}

	edit := storageleveldbversionedit.Edit{
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: input.ActiveWAL},
		PrevLogNumber:  storageleveldbversionedit.OptionalNumber{Present: true, Value: 0},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: input.NextFileNumber},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: input.ActiveSequence},
	}
	if !input.HasTable {
		if !zeroTable(input.Table) {
			return Plan{}, ErrUnexpectedTable
		}
	} else {
		if input.Table.Number == 0 || input.Table.FileSize == 0 {
			return Plan{}, ErrMissingTable
		}
		if input.Table.Number == input.ActiveWAL {
			return Plan{}, ErrInvalidFileCursor
		}
		if input.Table.FileSize > math.MaxInt64 {
			return Plan{}, ErrTableFileTooLarge
		}
		smallestSequence, largestSequence, err := validateBounds(input.Table.SmallestInternalKey, input.Table.LargestInternalKey)
		if err != nil {
			return Plan{}, err
		}
		if smallestSequence > input.FlushCutoff || largestSequence > input.FlushCutoff {
			return Plan{}, ErrTableSequenceBeyond
		}
		edit.NewFiles = []storageleveldbversionedit.NewFile{{
			Level: 0, Number: input.Table.Number, FileSize: input.Table.FileSize,
			Smallest: bytes.Clone(input.Table.SmallestInternalKey), Largest: bytes.Clone(input.Table.LargestInternalKey),
		}}
	}
	record, err := storageleveldbversionedit.Encode(edit, maxRecordBytes, maxFieldBytes)
	if err != nil {
		return Plan{}, err
	}
	return Plan{Edit: edit, Record: record}, nil
}

func zeroTable(table TableInfo) bool {
	return table.Number == 0 && table.FileSize == 0 && len(table.SmallestInternalKey) == 0 && len(table.LargestInternalKey) == 0
}

func validateBounds(smallest, largest []byte) (uint64, uint64, error) {
	if len(smallest) == 0 || len(largest) == 0 {
		return 0, 0, ErrMissingTable
	}
	smallestKey, err := storageleveldbinternalkey.Parse(smallest)
	if err != nil {
		return 0, 0, err
	}
	largestKey, err := storageleveldbinternalkey.Parse(largest)
	if err != nil {
		return 0, 0, err
	}
	// Both keys were parsed above, so Compare's parse refusal is unreachable.
	order, _ := storageleveldbinternalkey.Compare(smallest, largest)
	if order > 0 {
		return 0, 0, ErrInvalidTableBounds
	}
	return smallestKey.Sequence, largestKey.Sequence, nil
}
