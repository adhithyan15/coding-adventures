// Package ftleraseintentrecord encodes one retained NAND erase intent in a
// portable fixed-width frame.
package ftleraseintentrecord

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
	"math"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
)

const (
	// FrameSize is the exact encoded frame width.
	FrameSize = 52
	// MaxPageCount is the maximum number of stale-mask positions.
	MaxPageCount = 128
	// MaxCompletedErases is the portable integer ceiling shared with fixtures.
	MaxCompletedErases = uint64(1<<53 - 1)
)

var (
	ErrLength       = errors.New("erase intent record: invalid frame length")
	ErrMagic        = errors.New("erase intent record: invalid magic")
	ErrVersion      = errors.New("erase intent record: unsupported version")
	ErrKind         = errors.New("erase intent record: unsupported kind")
	ErrChecksum     = errors.New("erase intent record: checksum mismatch")
	ErrSequence     = errors.New("erase intent record: sequence must be nonzero")
	ErrBlock        = errors.New("erase intent record: block must be nonnegative")
	ErrGeneration   = errors.New("erase intent record: generation exceeds portable range")
	ErrPageCount    = errors.New("erase intent record: page count must be in 1..128")
	ErrUnusedBits   = errors.New("erase intent record: unused stale-mask bits must be clear")
	ErrNoStalePages = errors.New("erase intent record: stale mask must contain a set bit")
)

var castagnoli = crc32.MakeTable(crc32.Castagnoli)

// Encode validates an intent in scalar protocol order and writes its canonical
// 52-byte FTLE frame. A refusal returns an all-zero frame.
func Encode(intent ftleraseroleevidence.RetainedIntent) ([FrameSize]byte, error) {
	var frame [FrameSize]byte
	if intent.Sequence == 0 {
		return frame, ErrSequence
	}
	if intent.Block < 0 {
		return frame, ErrBlock
	}
	if intent.CompletedErases > MaxCompletedErases {
		return frame, ErrGeneration
	}
	if len(intent.Stale) < 1 || len(intent.Stale) > MaxPageCount {
		return frame, ErrPageCount
	}
	hasStale := false
	for page, stale := range intent.Stale {
		if stale {
			hasStale = true
			frame[32+page/8] |= byte(1 << uint(page%8))
		}
	}
	if !hasStale {
		return [FrameSize]byte{}, ErrNoStalePages
	}

	copy(frame[0:4], "FTLE")
	frame[4] = 1
	frame[5] = 1
	binary.LittleEndian.PutUint16(frame[6:8], uint16(len(intent.Stale)))
	binary.LittleEndian.PutUint64(frame[8:16], intent.Sequence)
	binary.LittleEndian.PutUint64(frame[16:24], uint64(intent.Block))
	binary.LittleEndian.PutUint64(frame[24:32], intent.CompletedErases)
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], castagnoli))
	return frame, nil
}

// Decode validates framing before scalar fields and returns an owned stale
// mask. Every refusal returns a zero intent.
func Decode(frame []byte) (ftleraseroleevidence.RetainedIntent, error) {
	if len(frame) != FrameSize {
		return ftleraseroleevidence.RetainedIntent{}, ErrLength
	}
	if string(frame[0:4]) != "FTLE" {
		return ftleraseroleevidence.RetainedIntent{}, ErrMagic
	}
	if frame[4] != 1 {
		return ftleraseroleevidence.RetainedIntent{}, ErrVersion
	}
	if frame[5] != 1 {
		return ftleraseroleevidence.RetainedIntent{}, ErrKind
	}
	if binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {
		return ftleraseroleevidence.RetainedIntent{}, ErrChecksum
	}

	sequence := binary.LittleEndian.Uint64(frame[8:16])
	if sequence == 0 {
		return ftleraseroleevidence.RetainedIntent{}, ErrSequence
	}
	block := binary.LittleEndian.Uint64(frame[16:24])
	if block > math.MaxInt64 {
		return ftleraseroleevidence.RetainedIntent{}, ErrBlock
	}
	generation := binary.LittleEndian.Uint64(frame[24:32])
	if generation > MaxCompletedErases {
		return ftleraseroleevidence.RetainedIntent{}, ErrGeneration
	}
	pageCount := binary.LittleEndian.Uint16(frame[6:8])
	if pageCount < 1 || pageCount > MaxPageCount {
		return ftleraseroleevidence.RetainedIntent{}, ErrPageCount
	}
	mask := frame[32:48]
	byteCount := (int(pageCount) + 7) / 8
	if pageCount%8 != 0 && mask[byteCount-1]&byte(0xff<<uint(pageCount%8)) != 0 {
		return ftleraseroleevidence.RetainedIntent{}, ErrUnusedBits
	}
	for _, value := range mask[byteCount:] {
		if value != 0 {
			return ftleraseroleevidence.RetainedIntent{}, ErrUnusedBits
		}
	}
	hasStale := false
	for _, value := range mask[:byteCount] {
		hasStale = hasStale || value != 0
	}
	if !hasStale {
		return ftleraseroleevidence.RetainedIntent{}, ErrNoStalePages
	}

	stale := make([]bool, int(pageCount))
	for page := range stale {
		stale[page] = mask[page/8]&(1<<uint(page%8)) != 0
	}
	return ftleraseroleevidence.RetainedIntent{
		Sequence: sequence, Block: int64(block), CompletedErases: generation, Stale: stale,
	}, nil
}
