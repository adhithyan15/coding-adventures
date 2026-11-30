package historicalweb

import (
	"bytes"
	"errors"
)

// ErrInvalidHTTP10StatusLine reports malformed or out-of-profile status lines
// and fields. It is returned by both the parser and encoder.
var ErrInvalidHTTP10StatusLine = errors.New("invalid HTTP/1.0 status line")

const http10StatusLinePrefix = "HTTP/1.0 "
const http10StatusLineEnd = "\r\n"

// HTTP10StatusLine contains the numeric status and its byte-preserving reason.
// The reason string owns its content when returned by ParseHTTP10StatusLine.
type HTTP10StatusLine struct {
	StatusCode int
	Reason     string
}

// validHTTP10Reason checks RFC TEXT octets without interpreting UTF-8.
// HT and non-control bytes other than DEL are the complete accepted alphabet.
func validHTTP10Reason[T ~string | ~[]byte](reason T) bool {
	for i := 0; i < len(reason); i++ {
		octet := reason[i]
		if octet == 0x09 || (octet >= 0x20 && octet != 0x7f) {
			continue
		}
		return false
	}
	return true
}

// ParseHTTP10StatusLine parses exactly one HWEB34 status line. It preserves
// arbitrary reason bytes in a detached Go string and consumes the full input.
func ParseHTTP10StatusLine(wire []byte) (HTTP10StatusLine, error) {
	var zero HTTP10StatusLine
	minimumWidth := len(http10StatusLinePrefix) + 3 + 1 + len(http10StatusLineEnd)
	if len(wire) < minimumWidth ||
		!bytes.HasPrefix(wire, []byte(http10StatusLinePrefix)) ||
		!bytes.HasSuffix(wire, []byte(http10StatusLineEnd)) {
		return zero, ErrInvalidHTTP10StatusLine
	}

	// The width guard makes each fixed digit and separator position safe.
	digitsStart := len(http10StatusLinePrefix)
	digitsEnd := digitsStart + 3
	statusCode := 0
	for i := digitsStart; i < digitsEnd; i++ {
		digit := wire[i]
		if digit < '0' || digit > '9' {
			return zero, ErrInvalidHTTP10StatusLine
		}
		// Convert the octet to int before arithmetic so no uint8 wrap occurs.
		statusCode = statusCode*10 + int(digit-'0')
	}
	if wire[digitsEnd] != ' ' || statusCode < 100 || statusCode > 599 {
		return zero, ErrInvalidHTTP10StatusLine
	}

	reasonStart := digitsEnd + 1
	reasonEnd := len(wire) - len(http10StatusLineEnd)
	reasonBytes := wire[reasonStart:reasonEnd]
	if !validHTTP10Reason(reasonBytes) {
		return zero, ErrInvalidHTTP10StatusLine
	}

	return HTTP10StatusLine{
		StatusCode: statusCode,
		Reason:     string(reasonBytes),
	}, nil
}

// EncodeHTTP10StatusLine emits the exact canonical spelling for one HWEB34
// status line. The result is newly allocated, including for an empty reason.
func EncodeHTTP10StatusLine(statusCode int, reason string) ([]byte, error) {
	if statusCode < 100 || statusCode > 599 || !validHTTP10Reason(reason) {
		return nil, ErrInvalidHTTP10StatusLine
	}

	// The reason can be arbitrarily long, so check before adding its width to
	// the fixed framing size and before requesting the output allocation.
	fixedWidth := len(http10StatusLinePrefix) + 3 + 1 + len(http10StatusLineEnd)
	maxInt := int(^uint(0) >> 1)
	if len(reason) > maxInt-fixedWidth {
		return nil, ErrInvalidHTTP10StatusLine
	}
	wire := make([]byte, 0, fixedWidth+len(reason))
	wire = append(wire, http10StatusLinePrefix...)
	wire = append(wire,
		byte('0'+statusCode/100),
		byte('0'+(statusCode/10)%10),
		byte('0'+statusCode%10),
	)
	wire = append(wire, ' ')
	wire = append(wire, reason...)
	wire = append(wire, http10StatusLineEnd...)
	return wire, nil
}
