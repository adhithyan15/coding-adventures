// Package storagewalcommitwitness encodes evidence that a preceding WAL
// commit append was acknowledged.
package storagewalcommitwitness

import (
	"encoding/binary"
	"errors"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

const (
	payloadBytes       = 28
	commitWitnessKind  = byte(4)
	maxPortableInteger = uint64(9_007_199_254_740_991)
)

// Witness names a transaction's immediately preceding commit rank.
type Witness struct {
	LSN       uint64
	TxID      uint64
	CommitLSN uint64
}

var (
	ErrLSN         = errors.New("commit witness LSN is invalid")
	ErrTxID        = errors.New("commit witness transaction ID is invalid")
	ErrCommitLSN   = errors.New("commit witness commit LSN is invalid")
	ErrPayloadSize = errors.New("commit witness payload has invalid size")
	ErrKind        = errors.New("commit witness payload kind is invalid")
	ErrReserved    = errors.New("commit witness payload has nonzero reserved bytes")
)

func validate(witness Witness) error {
	if witness.LSN == 0 || witness.LSN > maxPortableInteger {
		return ErrLSN
	}
	if witness.TxID == 0 || witness.TxID > maxPortableInteger {
		return ErrTxID
	}
	if witness.CommitLSN == 0 || witness.CommitLSN > maxPortableInteger || witness.CommitLSN+1 != witness.LSN {
		return ErrCommitLSN
	}
	return nil
}

// Encode returns an independently owned DBRF v1 frame for witness.
func Encode(witness Witness) ([]byte, error) {
	if err := validate(witness); err != nil {
		return nil, err
	}
	var payload [payloadBytes]byte
	payload[0] = commitWitnessKind
	binary.LittleEndian.PutUint64(payload[4:12], witness.LSN)
	binary.LittleEndian.PutUint64(payload[12:20], witness.TxID)
	binary.LittleEndian.PutUint64(payload[20:28], witness.CommitLSN)
	return storagerecordframe.Encode(payload[:])
}

// Decode validates the lower frame before the witness payload and fields.
func Decode(frame []byte) (Witness, error) {
	payload, err := storagerecordframe.Decode(frame)
	if err != nil {
		return Witness{}, err
	}
	if len(payload) != payloadBytes {
		return Witness{}, ErrPayloadSize
	}
	if payload[0] != commitWitnessKind {
		return Witness{}, ErrKind
	}
	if payload[1] != 0 || payload[2] != 0 || payload[3] != 0 {
		return Witness{}, ErrReserved
	}
	witness := Witness{
		LSN:       binary.LittleEndian.Uint64(payload[4:12]),
		TxID:      binary.LittleEndian.Uint64(payload[12:20]),
		CommitLSN: binary.LittleEndian.Uint64(payload[20:28]),
	}
	if err := validate(witness); err != nil {
		return Witness{}, err
	}
	return witness, nil
}
