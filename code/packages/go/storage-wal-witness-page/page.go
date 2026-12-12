// Package storagewalwitnesspage stores one commit witness in a fixed WAL page.
package storagewalwitnesspage

import (
	"encoding/binary"

	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
)

const (
	lengthBytes  = 4
	minimumFrame = 44
)

// EncodePage returns an owned fixed-width page containing one witness frame.
func EncodePage(pageBytes int64, witness storagewalcommitwitness.Witness) ([]byte, error) {
	if pageBytes < storagewalpageslot.MinPageBytes || pageBytes > storagewalpageslot.MaxPageBytes {
		return nil, storagewalpageslot.ErrPageSize
	}
	frame, err := storagewalcommitwitness.Encode(witness)
	if err != nil {
		return nil, err
	}
	page := make([]byte, int(pageBytes))
	binary.LittleEndian.PutUint32(page[:lengthBytes], uint32(len(frame)))
	copy(page[lengthBytes:lengthBytes+len(frame)], frame)
	return page, nil
}

// DecodePage returns zero vacancy or refusal values and a decoded witness only
// after the complete frame and zero padding have been verified.
func DecodePage(page []byte) (storagewalcommitwitness.Witness, bool, error) {
	if len(page) < storagewalpageslot.MinPageBytes || len(page) > storagewalpageslot.MaxPageBytes {
		return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrPageSize
	}
	frameLength := binary.LittleEndian.Uint32(page[:lengthBytes])
	if frameLength == 0 {
		if hasNonzero(page[lengthBytes:]) {
			return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrVacantPageContents
		}
		return storagewalcommitwitness.Witness{}, false, nil
	}
	available := len(page) - lengthBytes
	if frameLength < minimumFrame || frameLength > uint32(available) {
		return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrSlotFrameLength
	}
	frameEnd := lengthBytes + int(frameLength)
	witness, err := storagewalcommitwitness.Decode(page[lengthBytes:frameEnd])
	if err != nil {
		return storagewalcommitwitness.Witness{}, false, err
	}
	if hasNonzero(page[frameEnd:]) {
		return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrPadding
	}
	return witness, true, nil
}

func hasNonzero(data []byte) bool {
	for _, value := range data {
		if value != 0 {
			return true
		}
	}
	return false
}
