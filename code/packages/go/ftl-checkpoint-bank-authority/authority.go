// Package ftlcheckpointbankauthority encodes portable FTCA bank authority records.
package ftlcheckpointbankauthority

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
)

const (
	FrameSize               = 52
	minimumCheckpointLength = 16
	maximumCheckpointLength = 1220
)

var (
	ErrLength           = errors.New("checkpoint bank authority: invalid frame length")
	ErrMagic            = errors.New("checkpoint bank authority: invalid magic")
	ErrVersion          = errors.New("checkpoint bank authority: unsupported version")
	ErrBank             = errors.New("checkpoint bank authority: bank must be zero or one")
	ErrReserved         = errors.New("checkpoint bank authority: reserved bytes must be zero")
	ErrChecksum         = errors.New("checkpoint bank authority: checksum mismatch")
	ErrGeneration       = errors.New("checkpoint bank authority: generation must be nonzero")
	ErrCheckpointLength = errors.New("checkpoint bank authority: checkpoint length outside FTLC bounds")
)

var castagnoli = crc32.MakeTable(crc32.Castagnoli)

// Record identifies one bank generation and the exact mixed-sequence and FTLC
// width/checksum boundary that it published.
type Record struct {
	Bank               uint8
	Generation         uint64
	MixedSequence      uint64
	CheckpointLength   uint32
	CheckpointChecksum uint32
}

// Encode returns a canonical 52-byte FTCA record. Refusals return nil.
func Encode(record Record) ([]byte, error) {
	if record.Bank > 1 {
		return nil, ErrBank
	}
	if record.Generation == 0 {
		return nil, ErrGeneration
	}
	if !validCheckpointLength(record.CheckpointLength) {
		return nil, ErrCheckpointLength
	}
	frame := make([]byte, FrameSize)
	copy(frame[:4], "FTCA")
	frame[4] = 1
	frame[5] = record.Bank
	binary.LittleEndian.PutUint64(frame[8:16], record.Generation)
	binary.LittleEndian.PutUint64(frame[16:24], record.MixedSequence)
	binary.LittleEndian.PutUint32(frame[24:28], record.CheckpointLength)
	binary.LittleEndian.PutUint32(frame[28:32], record.CheckpointChecksum)
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], castagnoli))
	return frame, nil
}

// Decode checks exact framing and reserved fields before checksum, then admits
// generation and checkpoint width. Refusals return the exact zero Record.
func Decode(frame []byte) (Record, error) {
	if len(frame) != FrameSize {
		return Record{}, ErrLength
	}
	if string(frame[:4]) != "FTCA" {
		return Record{}, ErrMagic
	}
	if frame[4] != 1 {
		return Record{}, ErrVersion
	}
	if frame[5] > 1 {
		return Record{}, ErrBank
	}
	if frame[6] != 0 || frame[7] != 0 {
		return Record{}, ErrReserved
	}
	for _, value := range frame[32:48] {
		if value != 0 {
			return Record{}, ErrReserved
		}
	}
	if binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {
		return Record{}, ErrChecksum
	}
	record := Record{
		Bank:               frame[5],
		Generation:         binary.LittleEndian.Uint64(frame[8:16]),
		MixedSequence:      binary.LittleEndian.Uint64(frame[16:24]),
		CheckpointLength:   binary.LittleEndian.Uint32(frame[24:28]),
		CheckpointChecksum: binary.LittleEndian.Uint32(frame[28:32]),
	}
	if record.Generation == 0 {
		return Record{}, ErrGeneration
	}
	if !validCheckpointLength(record.CheckpointLength) {
		return Record{}, ErrCheckpointLength
	}
	return record, nil
}

func validCheckpointLength(length uint32) bool {
	return length >= minimumCheckpointLength && length <= maximumCheckpointLength
}
