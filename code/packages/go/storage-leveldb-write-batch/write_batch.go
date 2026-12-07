// Package storageleveldbwritebatch decodes one bounded LevelDB 1.23
// WriteBatch from a complete logical WAL record.
package storageleveldbwritebatch

import (
	"bytes"
	"encoding/binary"
	"errors"

	storageleveldblengthprefixed "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed"
)

const headerBytes = 12

// Kind identifies a Delete or Put operation in a WriteBatch.
type Kind uint8

const (
	Delete Kind = 0
	Put    Kind = 1
)

var (
	ErrInvalidOperationLimit = errors.New("LevelDB WriteBatch: negative operation limit")
	ErrTruncatedHeader       = errors.New("LevelDB WriteBatch: truncated header")
	ErrTooManyOperations     = errors.New("LevelDB WriteBatch: operation limit exceeded")
	ErrUnknownKind           = errors.New("LevelDB WriteBatch: unknown operation kind")
	ErrCountMismatch         = errors.New("LevelDB WriteBatch: operation count does not match header")
)

// Operation is one detached WriteBatch key/value mutation. Delete operations
// have a nil Value. Put operations may have an empty Value.
type Operation struct {
	Kind  Kind
	Key   []byte
	Value []byte
}

// Batch is one detached decoded WriteBatch. Sequence retains all 64 wire bits;
// internal-key sequence qualification belongs to a later replay layer.
type Batch struct {
	Sequence   uint64
	Operations []Operation
}

// Decode parses one complete WriteBatch record. It validates the configured
// operation limit before input, checks the declared count before operations,
// then validates each operation in wire order. Returned fields own their
// bytes, and every refusal returns a zero Batch.
func Decode(wire []byte, maxOperations int, maxFieldBytes uint32) (Batch, error) {
	if maxOperations < 0 {
		return Batch{}, ErrInvalidOperationLimit
	}
	if len(wire) < headerBytes {
		return Batch{}, ErrTruncatedHeader
	}
	sequence := binary.LittleEndian.Uint64(wire[:8])
	declaredCount := binary.LittleEndian.Uint32(wire[8:12])
	if uint64(declaredCount) > uint64(maxOperations) {
		return Batch{}, ErrTooManyOperations
	}

	position := headerBytes
	var operations []Operation
	for position < len(wire) {
		if len(operations) >= maxOperations {
			return Batch{}, ErrTooManyOperations
		}
		kind := Kind(wire[position])
		position++
		if kind != Delete && kind != Put {
			return Batch{}, ErrUnknownKind
		}
		key, consumed, err := storageleveldblengthprefixed.Read(wire[position:], maxFieldBytes)
		if err != nil {
			return Batch{}, err
		}
		position += consumed
		operation := Operation{Kind: kind, Key: key}
		if kind == Put {
			value, consumed, err := storageleveldblengthprefixed.Read(wire[position:], maxFieldBytes)
			if err != nil {
				return Batch{}, err
			}
			position += consumed
			operation.Value = value
		}
		operations = append(operations, operation)
	}
	if uint64(len(operations)) != uint64(declaredCount) {
		return Batch{}, ErrCountMismatch
	}
	for index := range operations {
		operations[index].Key = bytes.Clone(operations[index].Key)
		if operations[index].Kind == Put {
			operations[index].Value = bytes.Clone(operations[index].Value)
		}
	}
	return Batch{Sequence: sequence, Operations: operations}, nil
}
