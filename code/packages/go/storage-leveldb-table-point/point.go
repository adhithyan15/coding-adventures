// Package storageleveldbtablepoint resolves one LevelDB 1.23 internal-key
// lookup against a source that provides checked bytewise lower-bound reads.
package storageleveldbtablepoint

import (
	"bytes"
	"errors"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

var (
	ErrNilSource        = errors.New("LevelDB table point: nil source")
	ErrEntryBeforeProbe = errors.New("LevelDB table point: source returned entry before probe")
)

// Source provides a checked LevelDB bytewise internal-key lower bound.
type Source interface {
	LowerBound(key []byte) (storagesstrestartblock.Entry, bool, error)
}

// Kind identifies the result of looking up a key at a snapshot.
type Kind uint8

const (
	// Missing means no value or deletion is visible for the requested key.
	Missing Kind = iota
	// Value means a value is visible, including one with an empty payload.
	Value
	// Deleted means a deletion is visible.
	Deleted
)

// Result is the snapshot-visible value or deletion. Value is detached from the
// source. Sequence is zero for Missing and is the actual internal-key
// sequence for Value and Deleted.
type Result struct {
	Kind     Kind
	Sequence uint64
	Value    []byte
}

// Lookup reads the first internal key at or after the LevelDB snapshot probe.
// The source must order keys with storage-leveldb-internal-key.Compare.
func Lookup(source Source, userKey []byte, snapshot uint64) (Result, error) {
	if source == nil {
		return Result{}, ErrNilSource
	}
	probe, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{
		UserKey:  userKey,
		Sequence: snapshot,
		Kind:     storageleveldbinternalkey.Value,
	})
	if err != nil {
		return Result{}, err
	}

	entry, found, err := source.LowerBound(probe)
	if err != nil {
		return Result{}, err
	}
	if !found {
		return Result{}, nil
	}
	order, err := storageleveldbinternalkey.Compare(entry.Key, probe)
	if err != nil {
		return Result{}, err
	}
	if order < 0 {
		return Result{}, ErrEntryBeforeProbe
	}
	parsed, err := storageleveldbinternalkey.Parse(entry.Key)
	if err != nil {
		return Result{}, err
	}
	if !bytes.Equal(parsed.UserKey, userKey) {
		return Result{}, nil
	}
	if parsed.Kind == storageleveldbinternalkey.Deletion {
		return Result{Kind: Deleted, Sequence: parsed.Sequence}, nil
	}
	return Result{Kind: Value, Sequence: parsed.Sequence, Value: bytes.Clone(entry.Value)}, nil
}
