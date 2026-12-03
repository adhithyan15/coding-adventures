// Package storagessttableindex encodes opaque key and block-handle entries as
// one bounded LevelDB-style restart block.
package storagessttableindex

import (
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

// Entry is one opaque separator key and its stored-block handle.
// Encode preserves Entry order and key bytes without comparing them.
type Entry struct {
	Key    []byte
	Handle storagesstblockhandle.Handle
}

// Encode packs the supplied index entries into a restart block with every
// entry at a restart point, matching LevelDB 1.23 table index blocks. It does
// not choose separators, sort keys, or validate referenced extents. The
// returned payload is owned by the caller. Invalid handles and block limits
// return a nil payload and preserve the lower typed refusal.
func Encode(entries []Entry) ([]byte, error) {
	if len(entries) > storagesstrestartblock.MaxEntries {
		return nil, storagesstrestartblock.ErrTooManyEntries
	}
	builder, err := storagesstrestartblock.NewBuilder(1)
	if err != nil {
		return nil, err
	}
	for _, entry := range entries {
		value, err := storagesstblockhandle.Encode(entry.Handle)
		if err != nil {
			return nil, err
		}
		if err := builder.Add(storagesstrestartblock.Entry{Key: entry.Key, Value: value}); err != nil {
			return nil, err
		}
	}
	return builder.Snapshot(), nil
}
