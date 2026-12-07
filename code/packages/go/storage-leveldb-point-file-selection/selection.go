// Package storageleveldbpointfileselection selects the manifest files checked
// by one LevelDB 1.23 point lookup without opening those files.
package storageleveldbpointfileselection

import (
	"errors"
	"slices"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
)

var ErrUnconfiguredVersion = errors.New("LevelDB point file selection: unconfigured version")

// Select returns the files LevelDB checks for one user key and snapshot.
// Level-zero candidates are ordered newest file number first, followed by at
// most one internal-key lower-bound candidate from each higher level.
func Select(version storageleveldbfileversion.Version, user []byte, snapshot uint64) ([]storageleveldbfilerange.Metadata, error) {
	if _, configured := version.Level(0); !configured {
		return nil, ErrUnconfiguredVersion
	}
	probe, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{
		UserKey: user, Sequence: snapshot, Kind: storageleveldbinternalkey.Value,
	})
	if err != nil {
		return nil, err
	}

	var selected []storageleveldbfilerange.Metadata
	levelZero, _ := version.Level(0)
	for index := 0; index < levelZero.Len(); index++ {
		// At succeeds throughout [0, Len()) for an admitted immutable List.
		file, _ := levelZero.At(index)
		// Files in a configured Version have validated internal-key bounds.
		toSmallest, toLargest, _ := file.CompareUserBounds(user)
		if toSmallest >= 0 && toLargest <= 0 {
			metadata, _ := file.Metadata()
			selected = append(selected, metadata)
		}
	}
	slices.SortFunc(selected, func(left, right storageleveldbfilerange.Metadata) int {
		if left.Number > right.Number {
			return -1
		}
		if left.Number < right.Number {
			return 1
		}
		return 0
	})

	for level := uint32(1); level <= 6; level++ {
		// A configured Version owns a configured immutable List at every level.
		files, _ := version.Level(level)
		low, high := 0, files.Len()
		for low < high {
			middle := low + (high-low)/2
			// The index is in range, and both the file bound and encoded probe
			// are valid internal keys, so this checked comparison cannot refuse.
			file, _ := files.At(middle)
			order, _ := file.CompareLargestKey(probe)
			if order < 0 {
				low = middle + 1
			} else {
				high = middle
			}
		}
		if low == files.Len() {
			continue
		}
		file, _ := files.At(low)
		toSmallest, _, _ := file.CompareUserBounds(user)
		if toSmallest < 0 {
			continue
		}
		metadata, _ := file.Metadata()
		selected = append(selected, metadata)
	}
	return selected, nil
}
