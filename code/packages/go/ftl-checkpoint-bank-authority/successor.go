package ftlcheckpointbankauthority

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
)

const (
	successorVersion        = byte(2)
	maxSafeEraseCount       = uint64(9_007_199_254_740_991)
	successorGenerationFrom = 32
	successorEraseCountFrom = 40
)

var (
	ErrPredecessorGeneration = errors.New("checkpoint bank authority: predecessor generation must be nonzero")
	ErrGenerationAdjacency   = errors.New("checkpoint bank authority: generations are not adjacent")
	ErrPredecessorEraseCount = errors.New("checkpoint bank authority: predecessor erase count exceeds portable limit")
)

// Successor carries the current bank authority and the predecessor bank's
// generation and leading-block erase count in the same protected FTCA frame.
type Successor struct {
	Authority             Record
	PredecessorGeneration uint64
	PredecessorLeadErases uint64
}

// EncodeSuccessor returns a canonical version-two 52-byte FTCA frame.
// Refusals return nil.
func EncodeSuccessor(value Successor) ([]byte, error) {
	frame, err := Encode(value.Authority)
	if err != nil {
		return nil, err
	}
	if value.PredecessorGeneration == 0 {
		return nil, ErrPredecessorGeneration
	}
	if value.PredecessorGeneration != value.Authority.Generation-1 {
		return nil, ErrGenerationAdjacency
	}
	if value.PredecessorLeadErases > maxSafeEraseCount {
		return nil, ErrPredecessorEraseCount
	}
	frame[4] = successorVersion
	binary.LittleEndian.PutUint64(frame[successorGenerationFrom:successorEraseCountFrom], value.PredecessorGeneration)
	binary.LittleEndian.PutUint64(frame[successorEraseCountFrom:48], value.PredecessorLeadErases)
	binary.LittleEndian.PutUint32(frame[48:52], successorChecksum(frame))
	return frame, nil
}

// DecodeSuccessor admits one canonical version-two FTCA successor record.
// Refusals return the exact zero Successor.
func DecodeSuccessor(frame []byte) (Successor, error) {
	var zero Successor
	if len(frame) != FrameSize {
		return zero, ErrLength
	}
	if string(frame[:4]) != "FTCA" {
		return zero, ErrMagic
	}
	if frame[4] != successorVersion {
		return zero, ErrVersion
	}
	if frame[5] > 1 {
		return zero, ErrBank
	}
	if frame[6] != 0 || frame[7] != 0 {
		return zero, ErrReserved
	}
	if binary.LittleEndian.Uint32(frame[48:52]) != successorChecksum(frame) {
		return zero, ErrChecksum
	}
	authority := Record{
		Bank:               frame[5],
		Generation:         binary.LittleEndian.Uint64(frame[8:16]),
		MixedSequence:      binary.LittleEndian.Uint64(frame[16:24]),
		CheckpointLength:   binary.LittleEndian.Uint32(frame[24:28]),
		CheckpointChecksum: binary.LittleEndian.Uint32(frame[28:32]),
	}
	if authority.Generation == 0 {
		return zero, ErrGeneration
	}
	if !validCheckpointLength(authority.CheckpointLength) {
		return zero, ErrCheckpointLength
	}
	successor := Successor{
		Authority:             authority,
		PredecessorGeneration: binary.LittleEndian.Uint64(frame[successorGenerationFrom:successorEraseCountFrom]),
		PredecessorLeadErases: binary.LittleEndian.Uint64(frame[successorEraseCountFrom:48]),
	}
	if successor.PredecessorGeneration == 0 {
		return zero, ErrPredecessorGeneration
	}
	if successor.PredecessorGeneration != authority.Generation-1 {
		return zero, ErrGenerationAdjacency
	}
	if successor.PredecessorLeadErases > maxSafeEraseCount {
		return zero, ErrPredecessorEraseCount
	}
	return successor, nil
}

func successorChecksum(frame []byte) uint32 {
	return crc32.Checksum(frame[:48], castagnoli)
}
