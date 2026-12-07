// Package storageleveldbfileversion assembles immutable LevelDB per-level file
// snapshots into one globally indexed file version.
package storageleveldbfileversion

import (
	"errors"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
)

var (
	ErrUnconfiguredLevel   = errors.New("LevelDB file version: unconfigured level")
	ErrDuplicateLevel      = errors.New("LevelDB file version: duplicate level")
	ErrDuplicateFileNumber = errors.New("LevelDB file version: duplicate live file number")
)

// Version is an immutable snapshot of all seven LevelDB file levels and a
// lookup for every live file number.
type Version struct {
	configured bool
	levels     [7]storageleveldblevelfiles.List
	byNumber   map[uint64]storageleveldbfilerange.File
}

// New assembles the supplied level snapshots in input order. Omitted levels
// become configured empty lists. A file number can be live at most once.
func New(levels []storageleveldblevelfiles.List) (Version, error) {
	var version Version
	for level := uint32(0); level < uint32(len(version.levels)); level++ {
		// New admits every level in this fixed range, and an empty level has
		// no file metadata that could fail qualification.
		empty, _ := storageleveldblevelfiles.New(level, nil)
		version.levels[level] = empty
	}

	seenLevels := [7]bool{}
	for _, list := range levels {
		level, configured := list.Level()
		if !configured {
			return Version{}, ErrUnconfiguredLevel
		}
		// A configured List can only be constructed for a level in 0..6.
		if seenLevels[level] {
			return Version{}, ErrDuplicateLevel
		}
		seenLevels[level] = true

		version.levels[level] = list
		for index := 0; index < list.Len(); index++ {
			// At succeeds throughout the half-open range [0, Len()).
			file, _ := list.At(index)
			metadata, _ := file.Metadata()
			number := metadata.Number
			if version.byNumber == nil {
				version.byNumber = make(map[uint64]storageleveldbfilerange.File)
			}
			if _, exists := version.byNumber[number]; exists {
				return Version{}, ErrDuplicateFileNumber
			}
			version.byNumber[number] = file
		}
	}
	version.configured = true
	return version, nil
}

// Level returns the configured snapshot for a valid level. The zero Version
// and levels outside zero through six have no level result.
func (version Version) Level(level uint32) (storageleveldblevelfiles.List, bool) {
	if !version.configured || level >= uint32(len(version.levels)) {
		return storageleveldblevelfiles.List{}, false
	}
	return version.levels[level], true
}

// Find returns the live file declaration with number, if present.
func (version Version) Find(number uint64) (storageleveldbfilerange.File, bool) {
	if !version.configured {
		return storageleveldbfilerange.File{}, false
	}
	file, exists := version.byNumber[number]
	return file, exists
}
