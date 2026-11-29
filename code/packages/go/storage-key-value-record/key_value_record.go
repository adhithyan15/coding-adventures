// Package storagekeyvaluerecord encodes opaque key and value bytes into one
// detached, length-delimited record.
package storagekeyvaluerecord

import (
	"encoding/binary"
	"errors"

	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

const KeyLengthBytes = 4

var (
	ErrRecordWidth = errors.New("key-value record width is invalid")
	ErrKeyLength   = errors.New("key length exceeds record bytes")
)

// Encode returns a detached record containing the key length followed by the
// opaque key and value bytes. A refusal returns nil.
func Encode(key, value []byte) ([]byte, error) {
	maximum := uint64(storagepagelayout.MaxPageBytes)
	if uint64(len(key)) > maximum-KeyLengthBytes {
		return nil, ErrRecordWidth
	}
	valueCapacity := maximum - KeyLengthBytes - uint64(len(key))
	if uint64(len(value)) > valueCapacity {
		return nil, ErrRecordWidth
	}
	width := KeyLengthBytes + len(key) + len(value)
	record := make([]byte, width)
	binary.LittleEndian.PutUint32(record[:KeyLengthBytes], uint32(len(key)))
	copy(record[KeyLengthBytes:], key)
	copy(record[KeyLengthBytes+len(key):], value)
	return record, nil
}

// Decode validates one record and returns detached key and value bytes. Empty
// components are returned as nil slices. Refusals return nil components.
func Decode(record []byte) (key, value []byte, err error) {
	if len(record) < KeyLengthBytes || uint64(len(record)) > uint64(storagepagelayout.MaxPageBytes) {
		return nil, nil, ErrRecordWidth
	}
	keyLength := uint64(binary.LittleEndian.Uint32(record[:KeyLengthBytes]))
	available := uint64(len(record) - KeyLengthBytes)
	if keyLength > available {
		return nil, nil, ErrKeyLength
	}
	keyEnd := KeyLengthBytes + int(keyLength)
	key = append([]byte(nil), record[KeyLengthBytes:keyEnd]...)
	value = append([]byte(nil), record[keyEnd:]...)
	return key, value, nil
}
