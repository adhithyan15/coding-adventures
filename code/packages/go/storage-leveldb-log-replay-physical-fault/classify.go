// Package storageleveldblogreplayphysicalfault classifies checked cursor errors
// using one observed physical LevelDB block.
package storageleveldblogreplayphysicalfault

import (
	"errors"
	"math"

	storageleveldblogblockcursor "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

var (
	ErrInvalidObservation = errors.New("LevelDB replay fault: invalid block observation")
	ErrInvalidOffset      = errors.New("LevelDB replay fault: failing offset outside observation")
	ErrUnexpectedFault    = errors.New("LevelDB replay fault: incompatible cursor error")
)

// Action describes the LevelDB replay response to one physical cursor error.
type Action uint8

const (
	EndOfFile Action = iota
	SkipBlock
	ReportBadLength
	ReportChecksum
)

// Decision contains the physical recovery action and remaining observed bytes
// that the caller should associate with the event.
type Decision struct {
	Action    Action
	DropBytes int
}

// Classify validates the observed block geometry and absolute failing offset,
// then maps a replay cursor error to the pinned LevelDB recovery action. It
// performs no reads or logical-record state changes.
func Classify(blockStart int64, observedBytes int, offset int64, fault error) (Decision, error) {
	if blockStart < 0 || blockStart%storageleveldblogfragment.BlockBytes != 0 || observedBytes < 0 || observedBytes > storageleveldblogfragment.BlockBytes {
		return Decision{}, ErrInvalidObservation
	}
	if int64(observedBytes) > math.MaxInt64-blockStart {
		return Decision{}, ErrInvalidObservation
	}
	end := blockStart + int64(observedBytes)
	if offset < blockStart || offset >= end {
		return Decision{}, ErrInvalidOffset
	}
	remaining := int(end - offset)

	switch fault {
	case storageleveldblogblockcursor.ErrTruncatedHeader:
		if observedBytes == storageleveldblogfragment.BlockBytes || remaining >= storageleveldblogfragment.HeaderBytes {
			return Decision{}, ErrUnexpectedFault
		}
		return Decision{Action: EndOfFile, DropBytes: remaining}, nil
	case storageleveldblogfragment.ErrShortInput:
		if observedBytes == storageleveldblogfragment.BlockBytes || remaining < storageleveldblogfragment.HeaderBytes {
			return Decision{}, ErrUnexpectedFault
		}
		return Decision{Action: EndOfFile, DropBytes: remaining}, nil
	case storageleveldblogfragment.ErrInvalidBoundary:
		if remaining < storageleveldblogfragment.HeaderBytes {
			return Decision{}, ErrUnexpectedFault
		}
		if observedBytes == storageleveldblogfragment.BlockBytes {
			return Decision{Action: ReportBadLength, DropBytes: remaining}, nil
		}
		return Decision{Action: EndOfFile, DropBytes: remaining}, nil
	case storageleveldblogfragment.ErrChecksumMismatch:
		if remaining < storageleveldblogfragment.HeaderBytes {
			return Decision{}, ErrUnexpectedFault
		}
		return Decision{Action: ReportChecksum, DropBytes: remaining}, nil
	case storageleveldblogblockcursor.ErrZeroTypeSlot:
		if remaining < storageleveldblogfragment.HeaderBytes {
			return Decision{}, ErrUnexpectedFault
		}
		return Decision{Action: SkipBlock, DropBytes: remaining}, nil
	default:
		return Decision{}, ErrUnexpectedFault
	}
}
