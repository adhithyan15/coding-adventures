// Package storageleveldblogreplayrecords models LevelDB logical record recovery
// from already checked physical fragments.
package storageleveldblogreplayrecords

import (
	"errors"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
)

var (
	ErrNegativeOffset = errors.New("LevelDB log replay: negative physical offset")
	ErrNilReplayer    = errors.New("LevelDB log replay: nil replayer")
)

// DropReason classifies bytes discarded by a replay event.
type DropReason uint8

const (
	NoDrop DropReason = iota
	PartialBeforeFull
	PartialBeforeFirst
	OrphanMiddle
	OrphanLast
	UnknownType
	BadPhysicalRecord
)

// Drop describes a discarded logical-record extent. Bytes is zero when no
// bytes were dropped, while Reason distinguishes a reported empty bad record.
type Drop struct {
	Reason DropReason
	Bytes  uint64
}

// Outcome describes one Feed result. A completed record's Offset is the
// physical offset of its FULL or FIRST fragment. Drop may accompany a record
// when it supersedes a nonempty pending record.
type Outcome struct {
	Bytes    []byte
	Offset   int64
	Complete bool
	Drop     Drop
}

// Replayer owns one pending record. Calls must be serialized, and the value
// must not be copied after its first use.
type Replayer struct {
	assembler    storageleveldblogreassembly.Assembler
	pendingStart int64
}

// New creates a replay state machine with the configured logical-record cap.
func New(maxRecordBytes int) (Replayer, error) {
	assembler, err := storageleveldblogreassembly.New(maxRecordBytes)
	if err != nil {
		return Replayer{}, err
	}
	return Replayer{assembler: assembler}, nil
}

// Feed applies one checksum-qualified physical fragment at its absolute file
// offset. Known oversized fragments discard pending state and return the exact
// lower reassembly error with a zero Outcome.
func (replayer *Replayer) Feed(offset int64, fragment storageleveldblogfragment.Fragment) (Outcome, error) {
	if offset < 0 {
		return Outcome{}, ErrNegativeOffset
	}
	if replayer == nil {
		return Outcome{}, ErrNilReplayer
	}

	pendingBytes, pending := replayer.assembler.Pending()
	switch fragment.Type {
	case storageleveldblogfragment.Full, storageleveldblogfragment.First:
		var drop Drop
		if pending {
			if pendingBytes != 0 {
				reason := PartialBeforeFull
				if fragment.Type == storageleveldblogfragment.First {
					reason = PartialBeforeFirst
				}
				drop = Drop{Reason: reason, Bytes: uint64(pendingBytes)}
			}
			replayer.assembler.Reset()
		}
		record, complete, err := replayer.assembler.Accept(fragment)
		if err != nil {
			replayer.pendingStart = 0
			return Outcome{}, err
		}
		if fragment.Type == storageleveldblogfragment.Full {
			return Outcome{Bytes: record, Offset: offset, Complete: complete, Drop: drop}, nil
		}
		replayer.pendingStart = offset
		return Outcome{Complete: complete, Drop: drop}, nil

	case storageleveldblogfragment.Middle, storageleveldblogfragment.Last:
		if !pending {
			reason := OrphanMiddle
			if fragment.Type == storageleveldblogfragment.Last {
				reason = OrphanLast
			}
			return Outcome{Drop: Drop{Reason: reason, Bytes: uint64(len(fragment.Payload))}}, nil
		}
		record, complete, err := replayer.assembler.Accept(fragment)
		if err != nil {
			replayer.assembler.Reset()
			replayer.pendingStart = 0
			return Outcome{}, err
		}
		if !complete {
			return Outcome{}, nil
		}
		start := replayer.pendingStart
		replayer.pendingStart = 0
		return Outcome{Bytes: record, Offset: start, Complete: true}, nil

	default:
		dropped := uint64(pendingBytes) + uint64(len(fragment.Payload))
		replayer.assembler.Reset()
		replayer.pendingStart = 0
		return Outcome{Drop: Drop{Reason: UnknownType, Bytes: dropped}}, nil
	}
}

// BadPhysical discards a pending record and reports its byte count, including
// an empty pending record. The outer reader retains the physical error itself.
func (replayer *Replayer) BadPhysical() Drop {
	if replayer == nil {
		return Drop{}
	}
	pendingBytes, pending := replayer.assembler.Pending()
	if !pending {
		return Drop{}
	}
	replayer.End()
	return Drop{Reason: BadPhysicalRecord, Bytes: uint64(pendingBytes)}
}

// End silently discards any incomplete logical record at file EOF.
func (replayer *Replayer) End() {
	if replayer == nil {
		return
	}
	replayer.assembler.Reset()
	replayer.pendingStart = 0
}
