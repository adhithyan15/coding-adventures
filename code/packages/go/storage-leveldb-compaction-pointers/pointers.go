// Package storageleveldbcompactionpointers tracks immutable LevelDB compaction
// pointers by level.
package storageleveldbcompactionpointers

import (
	"bytes"
	"errors"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var ErrLevel = errors.New("LevelDB compaction pointer: invalid level")

// Pointers is an immutable snapshot of the latest compaction key at each
// level. Its zero value contains no pointers.
type Pointers struct {
	keys [7][]byte
}

// Apply returns a new snapshot after applying the edit's compact pointers in
// record order. Any refusal returns the original snapshot.
func (p Pointers) Apply(edit storageleveldbversionedit.Edit) (Pointers, error) {
	var assignments [7][]byte
	for _, declaration := range edit.CompactPointers {
		if declaration.Level >= uint32(len(assignments)) {
			return p, ErrLevel
		}
		if _, err := storageleveldbinternalkey.Parse(declaration.Key); err != nil {
			return p, err
		}
		assignments[declaration.Level] = declaration.Key
	}

	next := p
	for level, key := range assignments {
		if key != nil {
			next.keys[level] = bytes.Clone(key)
		}
	}
	return next, nil
}

// At returns the compaction key for level, if present. The returned bytes are
// detached from the immutable snapshot.
func (p Pointers) At(level uint32) ([]byte, bool) {
	if level >= uint32(len(p.keys)) || p.keys[level] == nil {
		return nil, false
	}
	return bytes.Clone(p.keys[level]), true
}
