// Package storageleveldblogrecordplan plans LevelDB physical fragments for
// one logical log record without enumerating the full record.
package storageleveldblogrecordplan

import (
	"errors"
	"math"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

var (
	ErrNegativeOffset = errors.New("LevelDB log record plan: append offset is negative")
	ErrNegativeLength = errors.New("LevelDB log record plan: payload length is negative")
	ErrExtentOverflow = errors.New("LevelDB log record plan: exclusive append end exceeds int64")
)

// Fragment describes zero padding followed by one physical fragment. Payload
// offsets are relative to the logical record. PaddingOffset and Offset are
// absolute append offsets.
type Fragment struct {
	PaddingOffset int64
	PaddingBytes  int64
	Offset        int64
	Type          storageleveldblogfragment.Type
	PayloadOffset int64
	PayloadLength int64
}

// Plan is an immutable checked description of one logical record append.
// Its zero value is an empty, exhausted plan.
type Plan struct {
	end          int64
	firstOffset  int64
	firstSpan    int64
	firstPadding int64
	firstPayload int64
	remaining    int64
	firstType    storageleveldblogfragment.Type
	single       bool
	valid        bool
}

// New checks the complete output extent in constant time and returns a plan
// whose independent cursors enumerate its physical fragment instructions.
func New(offset, payloadLength int64) (Plan, error) {
	if offset < 0 {
		return Plan{}, ErrNegativeOffset
	}
	if payloadLength < 0 {
		return Plan{}, ErrNegativeLength
	}

	const blockBytes = int64(storageleveldblogfragment.BlockBytes)
	const headerBytes = int64(storageleveldblogfragment.HeaderBytes)
	const maxPayloadBytes = int64(storageleveldblogfragment.MaxPayloadBytes)
	const maxInt64 = int64(math.MaxInt64)

	padding := int64(0)
	remainingBlock := blockBytes - offset%blockBytes
	if remainingBlock < headerBytes {
		padding = remainingBlock
	}
	if offset > maxInt64-padding {
		return Plan{}, ErrExtentOverflow
	}
	firstOffset := offset + padding
	remainingBlock = blockBytes - firstOffset%blockBytes
	firstCapacity := remainingBlock - headerBytes

	plan := Plan{
		firstOffset:  firstOffset,
		firstSpan:    remainingBlock,
		firstPadding: padding,
		firstType:    storageleveldblogfragment.Full,
		valid:        true,
	}
	if payloadLength <= firstCapacity {
		frameBytes := headerBytes + payloadLength
		if firstOffset > maxInt64-frameBytes {
			return Plan{}, ErrExtentOverflow
		}
		plan.end = firstOffset + frameBytes
		plan.firstPayload = payloadLength
		plan.single = true
		return plan, nil
	}

	plan.firstType = storageleveldblogfragment.First
	plan.firstPayload = firstCapacity
	plan.remaining = payloadLength - firstCapacity
	if firstOffset > maxInt64-remainingBlock {
		return Plan{}, ErrExtentOverflow
	}
	boundary := firstOffset + remainingBlock

	// Count only nonterminal full blocks. Subtracting one before division avoids
	// overflow-prone ceil division and leaves the final fragment in [1, M].
	fullBeforeLast := (plan.remaining - 1) / maxPayloadBytes
	lastPayload := plan.remaining - fullBeforeLast*maxPayloadBytes
	if fullBeforeLast > maxInt64/blockBytes {
		return Plan{}, ErrExtentOverflow
	}
	fullSpan := fullBeforeLast * blockBytes
	lastSpan := headerBytes + lastPayload
	if fullSpan > maxInt64-lastSpan {
		return Plan{}, ErrExtentOverflow
	}
	suffixSpan := fullSpan + lastSpan
	if boundary > maxInt64-suffixSpan {
		return Plan{}, ErrExtentOverflow
	}
	plan.end = boundary + suffixSpan
	return plan, nil
}

// End reports the checked exclusive end offset. It is zero for the zero Plan.
func (plan Plan) End() int64 {
	if !plan.valid {
		return 0
	}
	return plan.end
}

// Cursor returns an independent constant-size traversal of the plan.
func (plan Plan) Cursor() Cursor {
	if !plan.valid {
		return Cursor{}
	}
	return Cursor{
		valid:        true,
		first:        true,
		single:       plan.single,
		firstOffset:  plan.firstOffset,
		firstSpan:    plan.firstSpan,
		firstPadding: plan.firstPadding,
		firstPayload: plan.firstPayload,
		firstType:    plan.firstType,
		remaining:    plan.remaining,
	}
}

// Cursor is a mutable independent traversal. Its size is constant regardless
// of the logical payload length.
type Cursor struct {
	firstOffset   int64
	firstSpan     int64
	firstPadding  int64
	firstPayload  int64
	payloadOffset int64
	remaining     int64
	firstType     storageleveldblogfragment.Type
	first         bool
	single        bool
	valid         bool
	done          bool
}

// Next returns the next instruction, or false forever after exhaustion.
func (cursor *Cursor) Next() (Fragment, bool) {
	if cursor == nil || !cursor.valid || cursor.done {
		return Fragment{}, false
	}
	if cursor.first {
		cursor.first = false
		fragment := Fragment{
			PaddingOffset: cursor.firstOffset - cursor.firstPadding,
			PaddingBytes:  cursor.firstPadding,
			Offset:        cursor.firstOffset,
			Type:          cursor.firstType,
			PayloadLength: cursor.firstPayload,
		}
		if cursor.single {
			cursor.done = true
			return fragment, true
		}
		cursor.firstOffset += cursor.firstSpan
		cursor.payloadOffset = cursor.firstPayload
		return fragment, true
	}

	const blockBytes = int64(storageleveldblogfragment.BlockBytes)
	const maxPayloadBytes = int64(storageleveldblogfragment.MaxPayloadBytes)
	fragment := Fragment{
		PaddingOffset: cursor.firstOffset,
		Offset:        cursor.firstOffset,
		PayloadOffset: cursor.payloadOffset,
	}
	if cursor.remaining <= maxPayloadBytes {
		fragment.Type = storageleveldblogfragment.Last
		fragment.PayloadLength = cursor.remaining
		cursor.remaining = 0
		cursor.done = true
		return fragment, true
	}
	fragment.Type = storageleveldblogfragment.Middle
	fragment.PayloadLength = maxPayloadBytes
	cursor.remaining -= maxPayloadBytes
	cursor.firstOffset += blockBytes
	cursor.payloadOffset += maxPayloadBytes
	return fragment, true
}
