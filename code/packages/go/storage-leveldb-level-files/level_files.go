// Package storageleveldblevelfiles builds immutable ordered snapshots of one
// LevelDB file level.
package storageleveldblevelfiles

import (
	"errors"
	"slices"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
)

var (
	ErrLevel               = errors.New("LevelDB level files: level out of range")
	ErrWrongLevel          = errors.New("LevelDB level files: file belongs to another level")
	ErrDuplicateFileNumber = errors.New("LevelDB level files: duplicate file number")
	ErrOverlappingFiles    = errors.New("LevelDB level files: overlapping ranges")
)

// List is an immutable snapshot of files from one level. Values returned by
// At share only File state, whose boundaries are private and immutable.
type List struct {
	configured bool
	level      uint32
	files      []storageleveldbfilerange.File
}

// New validates file identity before sorting. Level zero allows overlap. For
// levels one through six, consecutive ranges must be strictly disjoint.
func New(level uint32, files []storageleveldbfilerange.File) (List, error) {
	if level > 6 {
		return List{}, ErrLevel
	}

	seenNumbers := make(map[uint64]struct{}, len(files))
	for _, file := range files {
		entry := file.Entry()
		// A configured boundary always contains an eight-byte internal-key
		// trailer. Entry's nil boundary therefore marks the zero File.
		if entry.Smallest == nil {
			return List{}, storageleveldbfilerange.ErrUnconfigured
		}
		if entry.Level != level {
			return List{}, ErrWrongLevel
		}
		if _, exists := seenNumbers[entry.Number]; exists {
			return List{}, ErrDuplicateFileNumber
		}
		seenNumbers[entry.Number] = struct{}{}
	}

	ordered := slices.Clone(files)
	slices.SortFunc(ordered, func(left, right storageleveldbfilerange.File) int {
		order, _ := storageleveldbfilerange.CompareSmallest(left, right)
		return order
	})
	if level != 0 {
		for index := 1; index < len(ordered); index++ {
			overlaps, _ := storageleveldbfilerange.Overlaps(ordered[index-1], ordered[index])
			if overlaps {
				return List{}, ErrOverlappingFiles
			}
		}
	}
	return List{configured: true, level: level, files: ordered}, nil
}

// Level reports the selected level. The zero List has no selected level.
func (list List) Level() (uint32, bool) {
	return list.level, list.configured
}

// Len reports the number of admitted files.
func (list List) Len() int {
	return len(list.files)
}

// At returns the file at index when it is in range. Returned File values are
// immutable and safe to share with other goroutines.
func (list List) At(index int) (storageleveldbfilerange.File, bool) {
	if index < 0 || index >= len(list.files) {
		return storageleveldbfilerange.File{}, false
	}
	return list.files[index], true
}
