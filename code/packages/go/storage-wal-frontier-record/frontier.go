// Package storagewalfrontierrecord encodes a portable committed-WAL frontier.
package storagewalfrontierrecord

import (
	"encoding/binary"
	"errors"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

const (
	FrameBytes          = 48
	payloadBytes        = 32
	maxPortable  uint64 = 9_007_199_254_740_991
)

// Record binds one epoch and generation to its durable commit rank.
type Record struct {
	Epoch         uint64
	Generation    uint64
	LastCommitLSN uint64
}

var (
	ErrWidth      = errors.New("WAL frontier frame has invalid width")
	ErrKind       = errors.New("WAL frontier payload has invalid kind")
	ErrVersion    = errors.New("WAL frontier payload version is unsupported")
	ErrGuard      = errors.New("WAL frontier publication guard is invalid")
	ErrReserved   = errors.New("WAL frontier reserved bytes are nonzero")
	ErrEpoch      = errors.New("WAL frontier epoch is invalid")
	ErrGeneration = errors.New("WAL frontier generation is invalid")
	ErrCommitLSN  = errors.New("WAL frontier commit rank is invalid")
)

func validate(record Record) error {
	if record.Epoch == 0 || record.Epoch > maxPortable {
		return ErrEpoch
	}
	if record.Generation == 0 || record.Generation > maxPortable {
		return ErrGeneration
	}
	if record.Generation == 1 {
		if record.LastCommitLSN != 0 {
			return ErrCommitLSN
		}
	} else if record.LastCommitLSN < 2 || record.LastCommitLSN > maxPortable {
		return ErrCommitLSN
	}
	return nil
}

// Encode returns an independently owned DBRF v1 frontier frame.
func Encode(record Record) ([]byte, error) {
	if err := validate(record); err != nil {
		return nil, err
	}
	payload := make([]byte, payloadBytes)
	copy(payload[:4], "DBWF")
	payload[4] = 1
	binary.LittleEndian.PutUint64(payload[8:16], record.Epoch)
	binary.LittleEndian.PutUint64(payload[16:24], record.Generation)
	binary.LittleEndian.PutUint64(payload[24:32], record.LastCommitLSN)
	return storagerecordframe.Encode(payload)
}

// Decode validates the exact frame width, lower DBRF bytes, payload fields, then record numbers.
func Decode(frame []byte) (Record, error) {
	if len(frame) != FrameBytes {
		return Record{}, ErrWidth
	}
	payload, err := storagerecordframe.Decode(frame)
	if err != nil {
		return Record{}, err
	}
	if string(payload[:4]) != "DBWF" {
		return Record{}, ErrKind
	}
	if payload[4] != 1 {
		return Record{}, ErrVersion
	}
	if payload[5] != 0 {
		return Record{}, ErrGuard
	}
	if payload[6] != 0 || payload[7] != 0 {
		return Record{}, ErrReserved
	}
	record := Record{
		Epoch:         binary.LittleEndian.Uint64(payload[8:16]),
		Generation:    binary.LittleEndian.Uint64(payload[16:24]),
		LastCommitLSN: binary.LittleEndian.Uint64(payload[24:32]),
	}
	if err := validate(record); err != nil {
		return Record{}, err
	}
	return record, nil
}
