// Package storageleveldbfilerange validates and compares LevelDB file-range
// declarations without applying them to a file set.
package storageleveldbfilerange

import (
	"bytes"
	"errors"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var (
	ErrLevel         = errors.New("LevelDB file range: level out of range")
	ErrInvertedRange = errors.New("LevelDB file range: smallest key is after largest key")
	ErrUnconfigured  = errors.New("LevelDB file range: unconfigured file")
)

// File is one immutable, validated VersionEdit file declaration. Its range
// keys are detached from the decoder result.
type File struct {
	configured bool
	level      uint32
	number     uint64
	size       uint64
	smallest   []byte
	largest    []byte
}

// Metadata is the fixed-width identity and size of a checked file declaration.
type Metadata struct {
	Level    uint32
	Number   uint64
	FileSize uint64
}

// New validates one decoded new-file declaration and copies both internal-key
// boundaries. Empty file contents and zero file numbers are representable.
func New(entry storageleveldbversionedit.NewFile) (File, error) {
	if entry.Level > 6 {
		return File{}, ErrLevel
	}
	order, err := storageleveldbinternalkey.Compare(entry.Smallest, entry.Largest)
	if err != nil {
		return File{}, err
	}
	if order > 0 {
		return File{}, ErrInvertedRange
	}
	return File{
		configured: true,
		level:      entry.Level,
		number:     entry.Number,
		size:       entry.FileSize,
		smallest:   bytes.Clone(entry.Smallest),
		largest:    bytes.Clone(entry.Largest),
	}, nil
}

// Entry returns a detached copy of the original VersionEdit declaration.
func (file File) Entry() storageleveldbversionedit.NewFile {
	if !file.configured {
		return storageleveldbversionedit.NewFile{}
	}
	return storageleveldbversionedit.NewFile{
		Level: file.level, Number: file.number, FileSize: file.size,
		Smallest: bytes.Clone(file.smallest), Largest: bytes.Clone(file.largest),
	}
}

// Metadata returns the admitted scalar fields without copying boundary bytes.
// It performs no allocation. The zero File returns zero metadata and false.
func (file File) Metadata() (Metadata, bool) {
	if !file.configured {
		return Metadata{}, false
	}
	return Metadata{Level: file.level, Number: file.number, FileSize: file.size}, true
}

// CompareUserBounds compares user against the user-key portions of the
// validated smallest and largest internal-key boundaries. Internal-key
// sequence and kind do not participate. The zero File returns zero results
// and ErrUnconfigured. It does not allocate or expose the stored boundaries.
func (file File) CompareUserBounds(user []byte) (toSmallest int, toLargest int, err error) {
	if !file.configured {
		return 0, 0, ErrUnconfigured
	}
	smallest, _ := storageleveldbinternalkey.Parse(file.smallest)
	largest, _ := storageleveldbinternalkey.Parse(file.largest)
	return bytes.Compare(user, smallest.UserKey), bytes.Compare(user, largest.UserKey), nil
}

// CompareLargestKey compares the largest validated internal key with probe
// using the LevelDB internal-key order. The zero File returns zero and
// ErrUnconfigured before inspecting probe. Malformed probes preserve the
// exact internal-key codec error. This operation does not allocate or expose
// the stored boundary.
func (file File) CompareLargestKey(probe []byte) (int, error) {
	if !file.configured {
		return 0, ErrUnconfigured
	}
	return storageleveldbinternalkey.Compare(file.largest, probe)
}

// CompareSmallest orders file declarations by smallest internal key, then by
// ascending file number. It is intended to order files within one level.
func CompareSmallest(left, right File) (int, error) {
	if !left.configured || !right.configured {
		return 0, ErrUnconfigured
	}
	order := compareValidated(left.smallest, right.smallest)
	if order != 0 {
		return order, nil
	}
	if left.number < right.number {
		return -1, nil
	}
	if left.number > right.number {
		return 1, nil
	}
	return 0, nil
}

// Overlaps reports whether two inclusive internal-key ranges intersect. The
// files may belong to different levels; callers choose the policy for levels.
func Overlaps(left, right File) (bool, error) {
	if !left.configured || !right.configured {
		return false, ErrUnconfigured
	}
	leftStartToRightEnd := compareValidated(left.smallest, right.largest)
	if leftStartToRightEnd > 0 {
		return false, nil
	}
	rightStartToLeftEnd := compareValidated(right.smallest, left.largest)
	return rightStartToLeftEnd <= 0, nil
}

// File boundaries can only enter through New and cannot be mutated through
// Entry. Internal-key comparison therefore cannot fail after File admission.
func compareValidated(left, right []byte) int {
	order, _ := storageleveldbinternalkey.Compare(left, right)
	return order
}
