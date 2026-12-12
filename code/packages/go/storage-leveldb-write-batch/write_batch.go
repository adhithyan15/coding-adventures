// Package storageleveldbwritebatch decodes one bounded LevelDB 1.23
// WriteBatch from a complete logical WAL record.
package storageleveldbwritebatch

import (
	"bytes"
	"encoding/binary"
	"errors"

	storageleveldblengthprefixed "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed"
	storageleveldbvarint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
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
	ErrDeleteHasValue        = errors.New("LevelDB WriteBatch: Delete operation has a nonempty value")
	ErrBatchTooLarge         = errors.New("LevelDB WriteBatch: encoded extent exceeds int range")
	ErrInvalidRecordLimit    = errors.New("LevelDB WriteBatch: negative record limit")
	ErrRecordTooLarge        = errors.New("LevelDB WriteBatch: encoded record exceeds limit")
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

// Encode serializes a detached canonical LevelDB WriteBatch. The operation
// count and every key/value are checked, and the complete output extent is
// calculated before allocating the result. Operation and field buffers must
// remain stable for the duration of the call. Sequence retains all 64 bits;
// internal-key sequence limits are enforced by a later replay layer.
func Encode(batch Batch, maxOperations int, maxFieldBytes uint32) ([]byte, error) {
	return encode(batch, maxOperations, maxFieldBytes, int(^uint(0)>>1))
}

// EncodeBounded serializes a canonical LevelDB WriteBatch whose complete
// encoded size, including its 12-byte header, does not exceed maxRecordBytes.
// The operation-count check precedes negative record-limit admission; existing
// operation and field validation precedes the final record-size comparison.
// The whole size is checked before allocating the result. Caller buffers must
// remain stable for the duration of the call.
func EncodeBounded(batch Batch, maxOperations int, maxFieldBytes uint32, maxRecordBytes int) ([]byte, error) {
	return encode(batch, maxOperations, maxFieldBytes, maxRecordBytes)
}

func encode(batch Batch, maxOperations int, maxFieldBytes uint32, maxRecordBytes int) ([]byte, error) {
	if err := validateOperationCount(uint64(len(batch.Operations)), maxOperations); err != nil {
		return nil, err
	}
	if maxRecordBytes < 0 {
		return nil, ErrInvalidRecordLimit
	}

	totalBytes := headerBytes
	for _, operation := range batch.Operations {
		if operation.Kind != Delete && operation.Kind != Put {
			return nil, ErrUnknownKind
		}
		if operation.Kind == Delete && len(operation.Value) != 0 {
			return nil, ErrDeleteHasValue
		}

		var err error
		totalBytes, err = checkedExtent(totalBytes, 1)
		if err != nil {
			return nil, err
		}
		totalBytes, err = checkedFieldExtent(totalBytes, operation.Key, maxFieldBytes)
		if err != nil {
			return nil, err
		}
		if operation.Kind == Put {
			totalBytes, err = checkedFieldExtent(totalBytes, operation.Value, maxFieldBytes)
			if err != nil {
				return nil, err
			}
		}
	}
	if totalBytes > maxRecordBytes {
		return nil, ErrRecordTooLarge
	}

	wire := make([]byte, totalBytes)
	binary.LittleEndian.PutUint64(wire[:8], batch.Sequence)
	binary.LittleEndian.PutUint32(wire[8:headerBytes], uint32(len(batch.Operations)))
	position := headerBytes
	for _, operation := range batch.Operations {
		wire[position] = byte(operation.Kind)
		position++
		var err error
		position, err = encodeFieldAt(wire, position, operation.Key, maxFieldBytes)
		if err != nil {
			return nil, err
		}
		if operation.Kind == Put {
			position, err = encodeFieldAt(wire, position, operation.Value, maxFieldBytes)
			if err != nil {
				return nil, err
			}
		}
	}
	return wire, nil
}

func validateOperationCount(count uint64, maxOperations int) error {
	if maxOperations < 0 {
		return ErrInvalidOperationLimit
	}
	if count > uint64(maxOperations) || count > uint64(^uint32(0)) {
		return ErrTooManyOperations
	}
	return nil
}

func checkedFieldExtent(totalBytes int, field []byte, maxFieldBytes uint32) (int, error) {
	if uint64(len(field)) > uint64(maxFieldBytes) {
		return 0, storageleveldblengthprefixed.ErrFieldTooLarge
	}
	var prefix [5]byte
	prefixBytes := len(storageleveldbvarint.Append32(prefix[:0], uint32(len(field))))
	withPrefix, err := checkedExtent(totalBytes, prefixBytes)
	if err != nil {
		return 0, err
	}
	withPayload, err := checkedExtent(withPrefix, len(field))
	if err != nil {
		return 0, err
	}
	return withPayload, nil
}

func checkedExtent(totalBytes, additionalBytes int) (int, error) {
	maxInt := int(^uint(0) >> 1)
	if totalBytes < 0 || additionalBytes < 0 || additionalBytes > maxInt-totalBytes {
		return 0, ErrBatchTooLarge
	}
	return totalBytes + additionalBytes, nil
}

func encodeFieldAt(wire []byte, position int, field []byte, maxFieldBytes uint32) (int, error) {
	encodedField, err := storageleveldblengthprefixed.Encode(field, maxFieldBytes)
	if err != nil {
		return 0, err
	}
	end, err := checkedExtent(position, len(encodedField))
	if err != nil || end > len(wire) {
		return 0, ErrBatchTooLarge
	}
	copy(wire[position:end], encodedField)
	return end, nil
}
