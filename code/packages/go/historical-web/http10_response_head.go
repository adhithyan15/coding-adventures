package historicalweb

import (
	"bytes"
	"errors"
)

// ErrInvalidHTTP10ResponseHead reports a malformed or incomplete response
// head. Component parser errors are reported through this sentinel.
var ErrInvalidHTTP10ResponseHead = errors.New("invalid HTTP/1.0 response head")

const http10ResponseHeadCRLF = "\r\n"

// HTTP10ResponseHead contains one validated status line and its ordered,
// byte-preserving header fields.
type HTTP10ResponseHead struct {
	StatusLine HTTP10StatusLine
	Headers    []HTTP10HeaderFieldLine
}

// ParseHTTP10ResponseHead parses one exact status line and complete header
// block. It accepts no entity body or suffix after the final empty line.
func ParseHTTP10ResponseHead(wire []byte) (HTTP10ResponseHead, error) {
	var zero HTTP10ResponseHead
	statusEnd := bytes.Index(wire, []byte(http10ResponseHeadCRLF))
	if statusEnd < 0 || statusEnd > len(wire)-len(http10ResponseHeadCRLF) {
		return zero, ErrInvalidHTTP10ResponseHead
	}

	// The successful two-byte match establishes this addition is within wire.
	statusLineEnd := statusEnd + len(http10ResponseHeadCRLF)
	statusLine, err := ParseHTTP10StatusLine(wire[:statusLineEnd])
	if err != nil {
		return zero, ErrInvalidHTTP10ResponseHead
	}
	headers, err := ParseHTTP10HeaderBlock(wire[statusLineEnd:])
	if err != nil {
		return zero, ErrInvalidHTTP10ResponseHead
	}

	return HTTP10ResponseHead{
		StatusLine: statusLine,
		Headers:    headers,
	}, nil
}
