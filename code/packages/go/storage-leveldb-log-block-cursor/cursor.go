// Package storageleveldblogblockcursor walks one observed LevelDB log block.
package storageleveldblogblockcursor

import (
	"encoding/binary"
	"errors"
	"math"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

var (
	ErrInvalidBlockStart = errors.New("LevelDB log block cursor: invalid block start")
	ErrBlockTooLarge     = errors.New("LevelDB log block cursor: observed block exceeds one block")
	ErrExtentOverflow    = errors.New("LevelDB log block cursor: observed end overflows int64")
	ErrTruncatedHeader   = errors.New("LevelDB log block cursor: truncated physical header")
	ErrZeroTypeSlot      = errors.New("LevelDB log block cursor: zero-type preallocated slot")
	ErrNonzeroTrailer    = errors.New("LevelDB log block cursor: nonzero block trailer")
)

// Item is one decoded physical fragment at its absolute file offset.
type Item struct {
	Offset   int64
	Fragment storageleveldblogfragment.Fragment
}

// Cursor walks a detached observation of one physical block. Copying a cursor
// forks its position while sharing immutable, privately owned observation data.
type Cursor struct {
	blockStart int64
	offset     int64
	observed   []byte
	terminal   error
	replay     bool
}

// New validates and copies one observed physical block. A final observation
// may be shorter than a block, as when reading the last block of a file.
func New(blockStart int64, observed []byte) (Cursor, error) {
	if blockStart < 0 || blockStart%storageleveldblogfragment.BlockBytes != 0 {
		return Cursor{}, ErrInvalidBlockStart
	}
	if len(observed) > storageleveldblogfragment.BlockBytes {
		return Cursor{}, ErrBlockTooLarge
	}
	if int64(len(observed)) > math.MaxInt64-blockStart {
		return Cursor{}, ErrExtentOverflow
	}
	owned := make([]byte, len(observed))
	copy(owned, observed)
	return Cursor{blockStart: blockStart, offset: blockStart, observed: owned}, nil
}

// NewForReplay creates the same checked, detached observation as New but
// preserves any CRC-qualified raw physical type and LevelDB's short-trailer
// replay rule. New retains its strict type and trailer policy.
func NewForReplay(blockStart int64, observed []byte) (Cursor, error) {
	cursor, err := New(blockStart, observed)
	if err != nil {
		return Cursor{}, err
	}
	cursor.replay = true
	return cursor, nil
}

// Offset returns the absolute next-fragment offset, or the offending offset
// after a malformed fragment makes the cursor terminal.
func (cursor *Cursor) Offset() int64 {
	if cursor == nil {
		return 0
	}
	return cursor.offset
}

// Next decodes one fragment. Errors are sticky, and Offset remains at the
// malformed frame so callers can identify the physical evidence precisely.
func (cursor *Cursor) Next() (Item, bool, error) {
	if cursor == nil {
		return Item{}, false, nil
	}
	if cursor.terminal != nil {
		return Item{}, false, cursor.terminal
	}

	position := int(cursor.offset - cursor.blockStart)
	if position == len(cursor.observed) {
		return Item{}, false, nil
	}

	remaining := cursor.observed[position:]
	if len(remaining) < storageleveldblogfragment.HeaderBytes {
		if len(cursor.observed) == storageleveldblogfragment.BlockBytes {
			if !cursor.replay {
				for _, value := range remaining {
					if value != 0 {
						return Item{}, false, cursor.fail(ErrNonzeroTrailer)
					}
				}
			}
			cursor.offset += int64(len(remaining))
			return Item{}, false, nil
		}
		return Item{}, false, cursor.fail(ErrTruncatedHeader)
	}

	if storageleveldblogfragment.Type(remaining[6]) == 0 && binary.LittleEndian.Uint16(remaining[4:6]) == 0 {
		return Item{}, false, cursor.fail(ErrZeroTypeSlot)
	}

	decode := storageleveldblogfragment.Decode
	if cursor.replay {
		decode = storageleveldblogfragment.DecodeFrame
	}
	fragment, consumed, err := decode(cursor.offset-cursor.blockStart, remaining)
	if err != nil {
		return Item{}, false, cursor.fail(err)
	}
	item := Item{Offset: cursor.offset, Fragment: fragment}
	cursor.offset += int64(consumed)
	return item, true, nil
}

func (cursor *Cursor) fail(err error) error {
	cursor.terminal = err
	return err
}
