// Package ftlmappingrecord defines the fixed DB05e1 portable metadata frame.
package ftlmappingrecord

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
)

const (
	// FrameSize is the byte width of every portable mapping record.
	FrameSize = 52
	// MaxCompletedErases is the largest count with exact shared-fixture support.
	MaxCompletedErases = uint64(9_007_199_254_740_991)
)

// Kind is the one-byte record operation code.
type Kind byte

const (
	// Publish installs a claimed logical owner during replay.
	Publish Kind = 1
	// Lose invalidates one earlier publication during replay.
	Lose Kind = 2
)

var (
	ErrLength           = errors.New("mapping record: invalid frame length")
	ErrMagic            = errors.New("mapping record: invalid magic")
	ErrVersion          = errors.New("mapping record: unsupported version")
	ErrReserved         = errors.New("mapping record: reserved bytes must be zero")
	ErrKind             = errors.New("mapping record: invalid kind")
	ErrChecksum         = errors.New("mapping record: checksum mismatch")
	ErrSequence         = errors.New("mapping record: sequence must be nonzero")
	ErrLogical          = errors.New("mapping record: logical address must be nonnegative")
	ErrPhysical         = errors.New("mapping record: physical address must be nonnegative")
	ErrEraseCount       = errors.New("mapping record: erase count exceeds portable range")
	ErrPriorPublication = errors.New("mapping record: invalid prior publication sequence")
)

var castagnoli = crc32.MakeTable(crc32.Castagnoli)

// Record contains the six scalar fields stored in a portable mapping frame.
type Record struct {
	Kind             Kind
	Sequence         uint64
	Logical          int64
	Physical         int64
	CompletedErases  uint64
	PriorPublication uint64
}

// Encode validates the scalar record and writes its canonical 52-byte frame.
// A refusal returns an all-zero frame.
func Encode(record Record) ([FrameSize]byte, error) {
	var frame [FrameSize]byte
	if err := validate(record); err != nil {
		return frame, err
	}
	copy(frame[0:4], "FTLM")
	frame[4] = 1
	frame[5] = byte(record.Kind)
	binary.LittleEndian.PutUint64(frame[8:16], record.Sequence)
	binary.LittleEndian.PutUint64(frame[16:24], uint64(record.Logical))
	binary.LittleEndian.PutUint64(frame[24:32], uint64(record.Physical))
	binary.LittleEndian.PutUint64(frame[32:40], record.CompletedErases)
	binary.LittleEndian.PutUint64(frame[40:48], record.PriorPublication)
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], castagnoli))
	return frame, nil
}

// Decode checks one frame in protocol order and returns scalar-owned data.
// Every refusal returns the zero Record.
func Decode(frame []byte) (Record, error) {
	if len(frame) != FrameSize {
		return Record{}, ErrLength
	}
	if string(frame[0:4]) != "FTLM" {
		return Record{}, ErrMagic
	}
	if frame[4] != 1 {
		return Record{}, ErrVersion
	}
	if frame[6] != 0 || frame[7] != 0 {
		return Record{}, ErrReserved
	}
	kind := Kind(frame[5])
	if kind != Publish && kind != Lose {
		return Record{}, ErrKind
	}
	if binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {
		return Record{}, ErrChecksum
	}
	record := Record{
		Kind:             kind,
		Sequence:         binary.LittleEndian.Uint64(frame[8:16]),
		Logical:          int64(binary.LittleEndian.Uint64(frame[16:24])),
		Physical:         int64(binary.LittleEndian.Uint64(frame[24:32])),
		CompletedErases:  binary.LittleEndian.Uint64(frame[32:40]),
		PriorPublication: binary.LittleEndian.Uint64(frame[40:48]),
	}
	if err := validate(record); err != nil {
		return Record{}, err
	}
	return record, nil
}

func validate(record Record) error {
	if record.Kind != Publish && record.Kind != Lose {
		return ErrKind
	}
	if record.Sequence == 0 {
		return ErrSequence
	}
	if record.Logical < 0 {
		return ErrLogical
	}
	if record.Physical < 0 {
		return ErrPhysical
	}
	if record.CompletedErases > MaxCompletedErases {
		return ErrEraseCount
	}
	if record.PriorPublication >= record.Sequence || (record.Kind == Lose && record.PriorPublication == 0) {
		return ErrPriorPublication
	}
	return nil
}
