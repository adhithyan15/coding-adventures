// Package storageleveldbversionfileedit prepares detached file mutations from
// one decoded LevelDB VersionEdit record.
package storageleveldbversionfileedit

import (
	"errors"
	"slices"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var ErrDeletionLevel = errors.New("LevelDB VersionEdit file patch: deletion level out of range")

// Patch is one immutable file mutation projection. Deletions are unique and
// sorted by level/number. Additions preserve their VersionEdit order.
type Patch struct {
	deleted []storageleveldbversionedit.DeletedFile
	added   []storageleveldbfilerange.File
}

// Prepare validates deletion levels before qualifying additions. It returns a
// zero Patch on every refusal.
func Prepare(edit storageleveldbversionedit.Edit) (Patch, error) {
	deletedSet := make(map[storageleveldbversionedit.DeletedFile]struct{}, len(edit.DeletedFiles))
	for _, deletion := range edit.DeletedFiles {
		if deletion.Level > 6 {
			return Patch{}, ErrDeletionLevel
		}
		deletedSet[deletion] = struct{}{}
	}
	deleted := make([]storageleveldbversionedit.DeletedFile, 0, len(deletedSet))
	for deletion := range deletedSet {
		deleted = append(deleted, deletion)
	}
	slices.SortFunc(deleted, compareDeleted)

	added := make([]storageleveldbfilerange.File, 0, len(edit.NewFiles))
	for _, entry := range edit.NewFiles {
		file, err := storageleveldbfilerange.New(entry)
		if err != nil {
			return Patch{}, err
		}
		added = append(added, file)
	}
	return Patch{deleted: deleted, added: added}, nil
}

// Deleted returns the normalized deletion pairs in level/number order.
func (patch Patch) Deleted() []storageleveldbversionedit.DeletedFile {
	if len(patch.deleted) == 0 {
		return nil
	}
	return slices.Clone(patch.deleted)
}

// Added returns the admitted files in original VersionEdit order. The slice
// is detached, and each File is itself immutable.
func (patch Patch) Added() []storageleveldbfilerange.File {
	if len(patch.added) == 0 {
		return nil
	}
	return slices.Clone(patch.added)
}

func compareDeleted(left, right storageleveldbversionedit.DeletedFile) int {
	if left.Level < right.Level {
		return -1
	}
	if left.Level > right.Level {
		return 1
	}
	if left.Number < right.Number {
		return -1
	}
	if left.Number > right.Number {
		return 1
	}
	return 0
}
