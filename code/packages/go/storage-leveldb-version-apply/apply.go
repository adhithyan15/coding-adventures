// Package storageleveldbversionapply applies detached file patches to
// immutable LevelDB file versions.
package storageleveldbversionapply

import (
	"bytes"
	"errors"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbversionfileedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-file-edit"
)

var (
	ErrUnconfiguredBase   = errors.New("LevelDB file version apply: unconfigured base")
	ErrDuplicateLiveFile  = errors.New("LevelDB file version apply: duplicate live file")
	ErrSameLevelFileReuse = errors.New("LevelDB file version apply: same-level file number reuse")
	ErrInvalidFileMove    = errors.New("LevelDB file version apply: invalid cross-level file move")
)

// Apply builds a new immutable version for one prepared patch. The base and
// patch remain unchanged, and every refusal returns the original base.
func Apply(base storageleveldbfileversion.Version, patch storageleveldbversionfileedit.Patch) (storageleveldbfileversion.Version, error) {
	if _, ok := base.Level(0); !ok {
		return storageleveldbfileversion.Version{}, ErrUnconfiguredBase
	}
	deletions := patch.Deleted()
	additions := patch.Added()
	if len(deletions) == 0 && len(additions) == 0 {
		return base, nil
	}

	var deletedFromBase map[uint64]storageleveldbfilerange.File
	var changed [7]bool

	for _, deletion := range deletions {
		file, exists := base.Find(deletion.Number)
		if !exists {
			continue
		}
		metadata, _ := file.Metadata()
		if metadata.Level != deletion.Level {
			continue
		}
		if deletedFromBase == nil {
			deletedFromBase = make(map[uint64]storageleveldbfilerange.File)
		}
		deletedFromBase[deletion.Number] = file
		changed[deletion.Level] = true
	}

	acceptedAdditions := make(map[uint64]struct{}, len(additions))
	var additionsByLevel [7][]storageleveldbfilerange.File
	for _, file := range additions {
		metadata, configured := file.Metadata()
		if !configured {
			return base, storageleveldbfilerange.ErrUnconfigured
		}
		if _, exists := acceptedAdditions[metadata.Number]; exists {
			return base, ErrDuplicateLiveFile
		}
		_, existedInBase := base.Find(metadata.Number)
		if existedInBase {
			if _, wasDeleted := deletedFromBase[metadata.Number]; !wasDeleted {
				return base, ErrDuplicateLiveFile
			}
		}
		if previous, wasDeleted := deletedFromBase[metadata.Number]; wasDeleted {
			previousMetadata, _ := previous.Metadata()
			if metadata.Level == previousMetadata.Level {
				return base, ErrSameLevelFileReuse
			}
			previousEntry := previous.Entry()
			entry := file.Entry()
			if metadata.FileSize != previousMetadata.FileSize || !bytes.Equal(entry.Smallest, previousEntry.Smallest) || !bytes.Equal(entry.Largest, previousEntry.Largest) {
				return base, ErrInvalidFileMove
			}
		}
		acceptedAdditions[metadata.Number] = struct{}{}
		additionsByLevel[metadata.Level] = append(additionsByLevel[metadata.Level], file)
		changed[metadata.Level] = true
	}

	levels := make([]storageleveldblevelfiles.List, 0, 7)
	for level := uint32(0); level < 7; level++ {
		if changed[level] {
			baseList, _ := base.Level(level)
			candidates := make([]storageleveldbfilerange.File, 0, baseList.Len()+len(additionsByLevel[level]))
			for index := 0; index < baseList.Len(); index++ {
				file, _ := baseList.At(index)
				metadata, _ := file.Metadata()
				if _, deleted := deletedFromBase[metadata.Number]; !deleted {
					candidates = append(candidates, file)
				}
			}
			candidates = append(candidates, additionsByLevel[level]...)
			list, err := storageleveldblevelfiles.New(level, candidates)
			if err != nil {
				return base, err
			}
			levels = append(levels, list)
			continue
		}
		list, _ := base.Level(level)
		levels = append(levels, list)
	}
	result, err := storageleveldbfileversion.New(levels)
	if err != nil {
		return base, err
	}
	return result, nil
}
