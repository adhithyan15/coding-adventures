// Package storageleveldbdirectoryrecovery composes one held LevelDB directory
// view into a complete read-only manifest, table, and WAL recovery result.
package storageleveldbdirectoryrecovery

import (
	"errors"
	"io/fs"
	"reflect"
	"strings"

	storageboundeddirectorylisting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bounded-directory-listing"
	storageleveldbcurrentrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-recovery"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
)

var (
	// ErrNilDirectory reports a nil caller-held filesystem view.
	ErrNilDirectory = errors.New("LevelDB directory recovery: nil directory")
	// ErrNilDirectoryEntry reports a nil entry in the single root listing.
	ErrNilDirectoryEntry = errors.New("LevelDB directory recovery: nil directory entry")
	// ErrInvalidEntryBasename reports an entry name that cannot be one basename.
	ErrInvalidEntryBasename = errors.New("LevelDB directory recovery: invalid entry basename")
)

// Directory is one caller-held filesystem view with a single root listing.
type Directory interface {
	fs.FS
	ReadDir(name string) ([]fs.DirEntry, error)
}

// Limits bounds manifest and WAL recovery independently.
type Limits struct {
	Manifest storageleveldbheldversionrecovery.Limits
	WAL      storageleveldbwalfilerecovery.Limits
}

// Recovered is the complete detached result of one directory recovery pass.
type Recovered struct {
	Manifest     storageleveldbheldversionrecovery.Recovered
	Tables       []storageleveldbtablecatalog.Table
	WAL          storageleveldbwalcatalogrecovery.Recovered
	LastSequence uint64
}

// Discovery is the detached catalog selected from one stable directory view.
// It contains no open files and can be passed to a later WAL replay step.
type Discovery struct {
	Manifest storageleveldbheldversionrecovery.Recovered
	Tables   []storageleveldbtablecatalog.Table
	Logs     []storageleveldbwalcatalog.Log
}

// Discover recovers CURRENT and its manifest, performs exactly one root
// listing, binds live tables, and selects the WAL basenames needed by the
// manifest. It performs no WAL opens or data reads.
func Discover(directory Directory, comparatorName string, limits storageleveldbheldversionrecovery.Limits) (Discovery, error) {
	discovery, _, err := DiscoverWithFileNames(directory, comparatorName, limits)
	return discovery, err
}

// DiscoverWithFileNames recovers CURRENT and its manifest, performs exactly
// one root listing, binds live tables, and selects the WAL basenames needed by
// the manifest. It performs no WAL opens or data reads. On success, names is a
// detached copy of every admitted basename in directory listing order,
// including names not selected by either catalog. On refusal, it returns zero
// Discovery and a nil names slice.
func DiscoverWithFileNames(directory Directory, comparatorName string, limits storageleveldbheldversionrecovery.Limits) (Discovery, []string, error) {
	if absent(directory) {
		return Discovery{}, nil, ErrNilDirectory
	}
	manifest, err := storageleveldbcurrentrecovery.Recover(directory, comparatorName, limits)
	if err != nil {
		return Discovery{}, nil, err
	}
	entries, err := directory.ReadDir(".")
	if err != nil {
		return Discovery{}, nil, err
	}
	names := make([]string, 0, len(entries))
	for _, entry := range entries {
		if absent(entry) {
			return Discovery{}, nil, ErrNilDirectoryEntry
		}
		name := entry.Name()
		if !validBasename(name) {
			return Discovery{}, nil, ErrInvalidEntryBasename
		}
		names = append(names, name)
	}
	discovery, err := bindCatalogs(manifest, names)
	if err != nil {
		return Discovery{}, nil, err
	}
	return discovery, names, nil
}

// DiscoverBounded recovers CURRENT and its held manifest, then collects one
// bounded directory stream. The caller supplies a filesystem view for the
// manifest and an opener for a stream over the same stable directory. The
// collector owns and closes any stream it acquires. Catalogs and returned
// names all come from the one sorted snapshot returned by Collect.
func DiscoverBounded(directory fs.FS, comparatorName string, limits storageleveldbheldversionrecovery.Limits, open storageboundeddirectorylisting.OpenFunc, maxEntries uint64) (Discovery, []string, error) {
	if absentFS(directory) {
		return Discovery{}, nil, ErrNilDirectory
	}
	manifest, err := storageleveldbcurrentrecovery.Recover(directory, comparatorName, limits)
	if err != nil {
		return Discovery{}, nil, err
	}
	names, err := storageboundeddirectorylisting.Collect(open, maxEntries)
	if err != nil {
		return Discovery{}, nil, err
	}
	for _, name := range names {
		if !validBasename(name) {
			return Discovery{}, nil, ErrInvalidEntryBasename
		}
	}
	discovery, err := bindCatalogs(manifest, names)
	if err != nil {
		return Discovery{}, nil, err
	}
	return discovery, names, nil
}

func absentFS(directory fs.FS) bool {
	if directory == nil {
		return true
	}
	reflected := reflect.ValueOf(directory)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Ptr, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}

func bindCatalogs(manifest storageleveldbheldversionrecovery.Recovered, names []string) (Discovery, error) {
	tables, err := storageleveldbtablecatalog.Bind(manifest.Snapshot.Files, names)
	if err != nil {
		return Discovery{}, err
	}
	logs, err := storageleveldbwalcatalog.Select(names, manifest.Snapshot.Counters.LogNumber, manifest.Snapshot.Counters.PrevLogNumber)
	if err != nil {
		return Discovery{}, err
	}
	return Discovery{Manifest: manifest, Tables: tables, Logs: logs}, nil
}

// Recover reads CURRENT and its held manifest, obtains one root listing,
// binds live tables, then selects and replays WALs through the same directory.
// The directory and its eligible file views must remain stable for the call.
// Every refusal returns a zero Recovered value.
func Recover(directory Directory, comparatorName string, limits Limits) (Recovered, error) {
	discovery, err := Discover(directory, comparatorName, limits.Manifest)
	if err != nil {
		return Recovered{}, err
	}
	wal, err := storageleveldbwalcatalogrecovery.Recover(directory, discovery.Logs, limits.WAL)
	if err != nil {
		return Recovered{}, err
	}

	lastSequence := discovery.Manifest.Snapshot.Counters.LastSequence
	if wal.HasSequence && wal.LastSequence > lastSequence {
		lastSequence = wal.LastSequence
	}
	return Recovered{
		Manifest:     discovery.Manifest,
		Tables:       discovery.Tables,
		WAL:          wal,
		LastSequence: lastSequence,
	}, nil
}

func absent(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	return reflected.Kind() == reflect.Ptr && reflected.IsNil()
}

func validBasename(name string) bool {
	return name != "" && name != "." && name != ".." &&
		!strings.ContainsAny(name, "/\x00")
}
