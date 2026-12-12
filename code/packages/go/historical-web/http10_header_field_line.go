package historicalweb

import (
	"bytes"
	"errors"
)

// ErrInvalidHTTP10HeaderFieldLine reports a malformed or out-of-profile
// HTTP/1.0 field line.
var ErrInvalidHTTP10HeaderFieldLine = errors.New("invalid HTTP/1.0 header field line")

const http10HeaderFieldLineEnd = "\r\n"

// HTTP10HeaderFieldLine holds the original field-name spelling and opaque
// value bytes as detached Go strings.
type HTTP10HeaderFieldLine struct {
	Name  string
	Value string
}

// validHTTP10HeaderName checks the RFC 1945 ASCII token alphabet. The exact
// tspecials are excluded; the surrounding range already excludes SP and HT.
func validHTTP10HeaderName(name []byte) bool {
	if len(name) == 0 {
		return false
	}
	for _, octet := range name {
		if octet < 0x21 || octet > 0x7e {
			return false
		}
		switch octet {
		case '(', ')', '<', '>', '@', ',', ';', ':', '\\', '"', '/', '[', ']', '?', '=', '{', '}':
			return false
		}
	}
	return true
}

// ParseHTTP10HeaderFieldLine parses one exact HWEB35 field-name/field-value
// line. It preserves the spelling and value bytes without interpretation.
func ParseHTTP10HeaderFieldLine(wire []byte) (HTTP10HeaderFieldLine, error) {
	var zero HTTP10HeaderFieldLine
	if len(wire) < 4 || !bytes.HasSuffix(wire, []byte(http10HeaderFieldLineEnd)) {
		return zero, ErrInvalidHTTP10HeaderFieldLine
	}

	// The minimum width and terminal CRLF are known before any slicing. Search
	// only the content, so the terminal pair cannot participate in delimiter
	// recognition. Any colon after the first belongs to the value.
	content := wire[:len(wire)-len(http10HeaderFieldLineEnd)]
	delimiter := bytes.IndexByte(content, ':')
	if delimiter <= 0 {
		return zero, ErrInvalidHTTP10HeaderFieldLine
	}
	nameBytes := content[:delimiter]
	valueBytes := content[delimiter+1:]
	if !validHTTP10HeaderName(nameBytes) || !validHTTP10Reason(valueBytes) {
		return zero, ErrInvalidHTTP10HeaderFieldLine
	}

	return HTTP10HeaderFieldLine{
		Name:  string(nameBytes),
		Value: string(valueBytes),
	}, nil
}
