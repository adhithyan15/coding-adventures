// Package storageleveldbheldversionrecovery recovers one immutable version
// snapshot from a caller-held LevelDB manifest descriptor.
package storageleveldbheldversionrecovery

import (
	"errors"

	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
	storageleveldbmanifestopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-open"
	storageleveldbmanifestreplay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-replay"
	storageleveldbversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery"
)

var ErrNoManifest = errors.New("LevelDB held version recovery: no configured manifest")

// Limits bounds record size, declarations per record, and field widths during
// checked manifest replay.
type Limits struct {
	MaxRecordBytes int
	MaxEntries     int
	MaxFieldBytes  uint32
}

// Recovered binds one exact CURRENT pointer to its complete manifest snapshot.
type Recovered struct {
	Pointer  storageleveldbcurrentpointer.Pointer
	Snapshot storageleveldbversionrecovery.Snapshot
}

// Recover replays one stable caller-held manifest view. It never opens a path
// or closes the held manifest, including when recovery refuses.
func Recover(manifest *storageleveldbmanifestopen.Manifest, comparatorName string, limits Limits) (Recovered, error) {
	if manifest == nil {
		return Recovered{}, ErrNoManifest
	}
	pointer := manifest.Pointer()
	if pointer.Name == "" {
		return Recovered{}, ErrNoManifest
	}

	replay, err := storageleveldbmanifestreplay.New(manifest, manifest.Size(), limits.MaxRecordBytes, limits.MaxEntries, limits.MaxFieldBytes)
	if err != nil {
		return Recovered{}, err
	}
	state := storageleveldbversionrecovery.New(comparatorName)
	for {
		record, ok, err := replay.Next()
		if err != nil {
			return Recovered{}, err
		}
		if !ok {
			break
		}
		state, err = state.Apply(record.Edit)
		if err != nil {
			return Recovered{}, err
		}
	}
	snapshot, err := state.Finish()
	if err != nil {
		return Recovered{}, err
	}
	return Recovered{Pointer: pointer, Snapshot: snapshot}, nil
}
