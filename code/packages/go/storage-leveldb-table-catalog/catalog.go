// Package storageleveldbtablecatalog binds immutable live file metadata to
// exact LevelDB table basenames from a caller-provided directory listing.
package storageleveldbtablecatalog

import (
	"cmp"
	"errors"
	"slices"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
)

var (
	ErrUnconfiguredVersion = errors.New("LevelDB table catalog: unconfigured file version")
	ErrZeroFileNumber      = errors.New("LevelDB table catalog: zero live file number")
	ErrAmbiguousTable      = errors.New("LevelDB table catalog: ambiguous table basename")
	ErrMissingTable        = errors.New("LevelDB table catalog: missing table basename")
)

// Table is a live table declaration bound to one exact observed basename.
type Table struct {
	Number       uint64
	Name         string
	DeclaredSize uint64
}

// Bind associates every live file in version with one observed .ldb or .sst
// basename. It preserves exact directory spelling, orders output by file
// number, and returns nil on any refusal. It borrows both inputs and performs
// no filesystem operations.
func Bind(version storageleveldbfileversion.Version, names []string) ([]Table, error) {
	if _, configured := version.Level(0); !configured {
		return nil, ErrUnconfiguredVersion
	}

	live := make([]Table, 0)
	for levelNumber := uint32(0); levelNumber < 7; levelNumber++ {
		// A configured Version always contains all seven configured lists.
		list, _ := version.Level(levelNumber)
		for position := 0; position < list.Len(); position++ {
			// At succeeds for each position below Len on an admitted List.
			file, _ := list.At(position)
			// Every file held by a checked List has admitted metadata.
			metadata, _ := file.Metadata()
			live = append(live, Table{Number: metadata.Number, DeclaredSize: metadata.FileSize})
		}
	}
	if len(live) == 0 {
		return nil, nil
	}

	slices.SortFunc(live, func(left, right Table) int {
		return cmp.Compare(left.Number, right.Number)
	})
	indexByNumber := make(map[uint64]int, len(live))
	for index, table := range live {
		if table.Number == 0 {
			return nil, ErrZeroFileNumber
		}
		indexByNumber[table.Number] = index
	}

	var ambiguous map[uint64]struct{}
	for _, name := range names {
		file, err := storageleveldbfilename.Parse(name)
		if err != nil || file.Kind != storageleveldbfilename.Table || file.Number == 0 {
			continue
		}
		index, wanted := indexByNumber[file.Number]
		if !wanted {
			continue
		}
		if live[index].Name != "" {
			if live[index].Name != name {
				if ambiguous == nil {
					ambiguous = make(map[uint64]struct{})
				}
				ambiguous[file.Number] = struct{}{}
			}
			continue
		}
		live[index].Name = name
	}

	for _, table := range live {
		if _, exists := ambiguous[table.Number]; exists {
			return nil, ErrAmbiguousTable
		}
		if table.Name == "" {
			return nil, ErrMissingTable
		}
	}
	return live, nil
}
