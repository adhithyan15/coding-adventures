// Package ftlcheckpointleaderaseintentrecord encodes a durable checkpoint-lead
// erase intent in one portable fixed-width frame.
package ftlcheckpointleaderaseintentrecord

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
)

const (
	// FrameSize is the exact encoded frame width.
	FrameSize               = 52
	maxPageCount            = 128
	maxBlockOrdinal         = 127
	maxPriorCompletedErases = uint64(1<<53 - 1)
)

var (
	ErrLength              = errors.New("checkpoint lead erase intent: invalid frame length")
	ErrMagic               = errors.New("checkpoint lead erase intent: invalid magic")
	ErrVersion             = errors.New("checkpoint lead erase intent: unsupported version")
	ErrBank                = errors.New("checkpoint lead erase intent: bank must be zero or one")
	ErrChecksum            = errors.New("checkpoint lead erase intent: checksum mismatch")
	ErrBlock               = errors.New("checkpoint lead erase intent: block must be in 0..127")
	ErrPageCount           = errors.New("checkpoint lead erase intent: page count must be in 1..128")
	ErrSequence            = errors.New("checkpoint lead erase intent: mixed sequence must be nonzero")
	ErrSuccessorGeneration = errors.New("checkpoint lead erase intent: successor generation must be at least two")
	ErrPriorWear           = errors.New("checkpoint lead erase intent: prior erase count exceeds portable range")
	ErrUnusedBits          = errors.New("checkpoint lead erase intent: unused stale-mask bits must be clear")
	ErrNoStalePages        = errors.New("checkpoint lead erase intent: stale mask must contain a set bit")
)

var castagnoli = crc32.MakeTable(crc32.Castagnoli)

// Record identifies the selected successor and the displaced lead's exact
// pre-erase identity and roles. Stale is ordered by page ordinal; true means
// Stale and false means Free. The successor generation's predecessor is one
// less under the admitted V2 authority relation.
type Record struct {
	Bank                 uint8
	Block                int64
	Sequence             uint64
	SuccessorGeneration  uint64
	PriorCompletedErases uint64
	Stale                []bool
}

// Encode validates fields in protocol order and writes the canonical 52-byte
// FTLR frame. A refusal returns an all-zero frame.
func Encode(record Record) ([FrameSize]byte, error) {
	var frame [FrameSize]byte
	if record.Bank > 1 {
		return frame, ErrBank
	}
	if record.Block < 0 || record.Block > maxBlockOrdinal {
		return frame, ErrBlock
	}
	if len(record.Stale) < 1 || len(record.Stale) > maxPageCount {
		return frame, ErrPageCount
	}
	if record.Sequence == 0 {
		return frame, ErrSequence
	}
	if record.SuccessorGeneration < 2 {
		return frame, ErrSuccessorGeneration
	}
	if record.PriorCompletedErases > maxPriorCompletedErases {
		return frame, ErrPriorWear
	}
	hasStale := false
	for page, stale := range record.Stale {
		if stale {
			hasStale = true
			frame[32+page/8] |= byte(1 << uint(page%8))
		}
	}
	if !hasStale {
		return [FrameSize]byte{}, ErrNoStalePages
	}

	copy(frame[0:4], "FTLR")
	frame[4] = 1
	frame[5] = record.Bank
	frame[6] = byte(record.Block)
	frame[7] = byte(len(record.Stale))
	binary.LittleEndian.PutUint64(frame[8:16], record.Sequence)
	binary.LittleEndian.PutUint64(frame[16:24], record.SuccessorGeneration)
	binary.LittleEndian.PutUint64(frame[24:32], record.PriorCompletedErases)
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], castagnoli))
	return frame, nil
}

// Decode validates the frame in protocol order and returns an owned Stale
// slice. Every refusal returns the exact zero Record.
func Decode(frame []byte) (Record, error) {
	if len(frame) != FrameSize {
		return Record{}, ErrLength
	}
	if string(frame[0:4]) != "FTLR" {
		return Record{}, ErrMagic
	}
	if frame[4] != 1 {
		return Record{}, ErrVersion
	}
	if frame[5] > 1 {
		return Record{}, ErrBank
	}
	if binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {
		return Record{}, ErrChecksum
	}
	if frame[6] > maxBlockOrdinal {
		return Record{}, ErrBlock
	}
	pageCount := int(frame[7])
	if pageCount < 1 || pageCount > maxPageCount {
		return Record{}, ErrPageCount
	}
	sequence := binary.LittleEndian.Uint64(frame[8:16])
	if sequence == 0 {
		return Record{}, ErrSequence
	}
	successorGeneration := binary.LittleEndian.Uint64(frame[16:24])
	if successorGeneration < 2 {
		return Record{}, ErrSuccessorGeneration
	}
	priorWear := binary.LittleEndian.Uint64(frame[24:32])
	if priorWear > maxPriorCompletedErases {
		return Record{}, ErrPriorWear
	}
	mask := frame[32:48]
	byteCount := (pageCount + 7) / 8
	if pageCount%8 != 0 && mask[byteCount-1]&byte(0xff<<uint(pageCount%8)) != 0 {
		return Record{}, ErrUnusedBits
	}
	for _, value := range mask[byteCount:] {
		if value != 0 {
			return Record{}, ErrUnusedBits
		}
	}
	hasStale := false
	for _, value := range mask[:byteCount] {
		hasStale = hasStale || value != 0
	}
	if !hasStale {
		return Record{}, ErrNoStalePages
	}

	stale := make([]bool, pageCount)
	for page := range stale {
		stale[page] = mask[page/8]&(1<<uint(page%8)) != 0
	}
	return Record{
		Bank: frame[5], Block: int64(frame[6]), Sequence: sequence,
		SuccessorGeneration: successorGeneration, PriorCompletedErases: priorWear, Stale: stale,
	}, nil
}
