// Package storageleveldblogrecordwrite appends one LevelDB logical log record
// through exact positional writes.
package storageleveldblogrecordwrite

import (
	"io"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogrecordplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan"
)

// Append validates the complete record extent before writing, then emits each
// required zero trailer and physical frame through exact WriterAt calls. The
// caller owns the exclusive append position and must keep payload stable for
// the duration of the call. A refused write returns its exact error and end 0.
func Append(writer io.WriterAt, offset int64, payload []byte) (int64, error) {
	if writer == nil {
		return 0, storageexactwriteat.ErrNilWriter
	}
	plan, err := storageleveldblogrecordplan.New(offset, int64(len(payload)))
	if err != nil {
		return 0, err
	}

	var trailerPadding [storageleveldblogfragment.HeaderBytes - 1]byte
	cursor := plan.Cursor()
	for {
		instruction, ok := cursor.Next()
		if !ok {
			break
		}
		if instruction.PaddingBytes > 0 {
			padding := trailerPadding[:int(instruction.PaddingBytes)]
			if err := storageexactwriteat.Write(writer, padding, instruction.PaddingOffset); err != nil {
				return 0, err
			}
		}
		payloadStart := int(instruction.PayloadOffset)
		payloadEnd := payloadStart + int(instruction.PayloadLength)
		frame, err := storageleveldblogfragment.Encode(instruction.Offset%storageleveldblogfragment.BlockBytes, instruction.Type, payload[payloadStart:payloadEnd])
		if err != nil {
			return 0, err
		}
		if err := storageexactwriteat.Write(writer, frame, instruction.Offset); err != nil {
			return 0, err
		}
	}
	return plan.End(), nil
}
