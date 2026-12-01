package historicalweb

import (
	"bytes"
	"errors"
)

// ErrInvalidHTTP10HeaderBlock reports an incomplete or malformed HTTP/1.0
// header block.
var ErrInvalidHTTP10HeaderBlock = errors.New("invalid HTTP/1.0 header block")

const http10HeaderBlockCRLF = "\r\n"

// ParseHTTP10HeaderBlock parses zero or more HWEB35 field lines and one final
// empty line. The returned field slice preserves source order and duplicates.
func ParseHTTP10HeaderBlock(wire []byte) ([]HTTP10HeaderFieldLine, error) {
	fields := make([]HTTP10HeaderFieldLine, 0)
	cursor := 0

	for {
		// The search starts at the first unconsumed byte. A match proves its
		// relative offset and the following CRLF fit within the remaining input.
		relative := bytes.Index(wire[cursor:], []byte(http10HeaderBlockCRLF))
		remaining := len(wire) - cursor
		if relative < 0 || relative > remaining-len(http10HeaderBlockCRLF) {
			return nil, ErrInvalidHTTP10HeaderBlock
		}
		lineEnd := cursor + relative
		nextCursor := lineEnd + len(http10HeaderBlockCRLF)

		if lineEnd == cursor {
			if nextCursor != len(wire) {
				return nil, ErrInvalidHTTP10HeaderBlock
			}
			return fields, nil
		}

		field, err := ParseHTTP10HeaderFieldLine(wire[cursor:nextCursor])
		if err != nil {
			return nil, ErrInvalidHTTP10HeaderBlock
		}
		fields = append(fields, field)
		cursor = nextCursor
	}
}
