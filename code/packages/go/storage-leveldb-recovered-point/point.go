// Package storageleveldbrecoveredpoint resolves a read-only snapshot across
// recovered WAL runs and manifest-declared table files.
package storageleveldbrecoveredpoint

import (
	"errors"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbversionpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-point"
	storageleveldbwalpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-point"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var ErrInvalidActive = errors.New("LevelDB recovered point: invalid active WAL candidate")

// Source identifies the recovered layer that supplied a visible point.
type Source uint8

const (
	// SourceNone identifies a complete miss.
	SourceNone Source = iota
	// SourceWAL identifies a hit from a recovered WAL run.
	SourceWAL
	// SourceTable identifies a hit from a manifest-declared table.
	SourceTable
)

// Result contains the visible point, its source layer, and the winning file
// number. A miss is the zero Result.
type Result struct {
	Point      storageleveldbtablepoint.Result
	Source     Source
	FileNumber uint64
}

// Lookup resolves user at snapshot. It checks callback and manifest
// configuration first, queries immutable WAL runs before any table callback,
// and falls back to the file-version traversal only on a complete WAL miss.
// Recovered inputs and the callback are borrowed only for the duration of the
// call. Lower layers detach values returned in a hit.
func Lookup(
	recovered storageleveldbdirectoryrecovery.Recovered,
	read storageleveldbversionpoint.ReadTable,
	user []byte,
	snapshot uint64,
) (Result, error) {
	return lookupWithActive(recovered, read, user, snapshot, storageleveldbwalpoint.Result{})
}

// LookupWithActive resolves older WAL runs at frozenSnapshot, then folds in
// one already-qualified active WAL candidate. A WAL hit suppresses table I/O;
// only a complete WAL miss traverses the manifest tables at frozenSnapshot.
func LookupWithActive(
	recovered storageleveldbdirectoryrecovery.Recovered,
	read storageleveldbversionpoint.ReadTable,
	user []byte,
	frozenSnapshot uint64,
	active storageleveldbwalpoint.Result,
) (Result, error) {
	return lookupWithActive(recovered, read, user, frozenSnapshot, active)
}

func lookupWithActive(
	recovered storageleveldbdirectoryrecovery.Recovered,
	read storageleveldbversionpoint.ReadTable,
	user []byte,
	snapshot uint64,
	active storageleveldbwalpoint.Result,
) (Result, error) {
	version := recovered.Manifest.Snapshot.Files
	if read == nil {
		return Result{}, storageleveldbversionpoint.ErrNilReadTable
	}
	if _, configured := version.Level(0); !configured {
		// Reuse the lower checked refusal identity. Its unconfigured check is
		// before candidate traversal and cannot invoke the supplied callback.
		_, err := storageleveldbversionpoint.Lookup(version, read, user, snapshot)
		return Result{}, err
	}
	if active.Point.Kind != storagelsmversionedmemtable.ReadMissing &&
		active.Point.Kind != storagelsmversionedmemtable.ReadValue &&
		active.Point.Kind != storagelsmversionedmemtable.ReadDeleted {
		return Result{}, ErrInvalidActive
	}
	if (active.Point.Kind == storagelsmversionedmemtable.ReadValue || active.Point.Kind == storagelsmversionedmemtable.ReadDeleted) && active.LogNumber == 0 {
		return Result{}, ErrInvalidActive
	}

	wal, err := storageleveldbwalpoint.Lookup(recovered.WAL.Runs, user, snapshot)
	if err != nil {
		return Result{}, err
	}
	wal = storageleveldbwalpoint.Choose(wal, active)
	switch wal.Point.Kind {
	case storagelsmversionedmemtable.ReadValue:
		return Result{
			Point: storageleveldbtablepoint.Result{
				Kind: storageleveldbtablepoint.Value, Sequence: wal.Point.Sequence, Value: wal.Point.Value,
			},
			Source: SourceWAL, FileNumber: wal.LogNumber,
		}, nil
	case storagelsmversionedmemtable.ReadDeleted:
		return Result{
			Point: storageleveldbtablepoint.Result{
				Kind: storageleveldbtablepoint.Deleted, Sequence: wal.Point.Sequence,
			},
			Source: SourceWAL, FileNumber: wal.LogNumber,
		}, nil
	case storagelsmversionedmemtable.ReadMissing:
		// Only a complete WAL miss falls through to manifest file candidates.
	default:
		// The checked recovery path constructs FrozenRun values whose ReadKind
		// set is closed. This branch guards against an incompatible lower change.
		panic("LevelDB recovered point invariant: WAL point returned an unknown kind")
	}

	table, err := storageleveldbversionpoint.Lookup(version, read, user, snapshot)
	if err != nil {
		return Result{}, err
	}
	if table.Point.Kind == storageleveldbtablepoint.Missing {
		return Result{}, nil
	}
	return Result{Point: table.Point, Source: SourceTable, FileNumber: table.FileNumber}, nil
}
