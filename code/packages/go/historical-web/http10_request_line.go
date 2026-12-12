package historicalweb

import (
	"bytes"
	"errors"
)

// ErrInvalidHTTP10RequestLine reports malformed or out-of-profile request
// lines and fields. It is returned by both the parser and encoder.
var ErrInvalidHTTP10RequestLine = errors.New("invalid HTTP/1.0 request line")

const http10RequestLineSuffix = " HTTP/1.0\r\n"

// HTTP10RequestLine holds the two fields represented by HWEB33. The parser
// returns owned strings and does not retain the caller's wire slice.
type HTTP10RequestLine struct {
	Method string
	Target string
}

func validHTTP10Method(method string) bool {
	return method == "GET" || method == "HEAD" || method == "POST"
}

// validHTTP10Target applies this profile's closed ASCII path alphabet to both
// parser byte slices and encoder strings without converting or copying them.
func validHTTP10Target[T ~string | ~[]byte](target T) bool {
	if len(target) == 0 || target[0] != '/' {
		return false
	}
	for i := 0; i < len(target); i++ {
		b := target[i]
		if (b >= 'A' && b <= 'Z') ||
			(b >= 'a' && b <= 'z') ||
			(b >= '0' && b <= '9') ||
			b == '/' || b == '.' || b == '_' || b == '-' {
			continue
		}
		return false
	}
	return true
}

// ParseHTTP10RequestLine parses exactly one HWEB33 HTTP/1.0 request line.
// It accepts only the exact method, target, spacing, version, and CRLF profile.
func ParseHTTP10RequestLine(wire []byte) (HTTP10RequestLine, error) {
	var zero HTTP10RequestLine
	if len(wire) < len(http10RequestLineSuffix)+5 || !bytes.HasSuffix(wire, []byte(http10RequestLineSuffix)) {
		return zero, ErrInvalidHTTP10RequestLine
	}

	separator := bytes.IndexByte(wire[:len("HEAD")+1], ' ')
	if separator <= 0 || separator > len("HEAD") {
		return zero, ErrInvalidHTTP10RequestLine
	}
	suffixStart := len(wire) - len(http10RequestLineSuffix)
	targetStart := separator + 1
	if targetStart >= suffixStart {
		return zero, ErrInvalidHTTP10RequestLine
	}

	methodBytes := wire[:separator]
	targetBytes := wire[targetStart:suffixStart]
	if !validHTTP10Method(string(methodBytes)) || !validHTTP10Target(targetBytes) {
		return zero, ErrInvalidHTTP10RequestLine
	}

	return HTTP10RequestLine{
		Method: string(methodBytes),
		Target: string(targetBytes),
	}, nil
}

// EncodeHTTP10RequestLine emits the canonical HWEB33 spelling for valid fields.
// The result is freshly allocated and independent of the input strings.
func EncodeHTTP10RequestLine(method, target string) ([]byte, error) {
	if !validHTTP10Method(method) || !validHTTP10Target(target) {
		return nil, ErrInvalidHTTP10RequestLine
	}

	// The method has already been restricted to three or four bytes. Check the
	// variable target width before computing capacity so the sum cannot wrap.
	fixedWidth := len(method) + 1 + len(http10RequestLineSuffix)
	maxInt := int(^uint(0) >> 1)
	if len(target) > maxInt-fixedWidth {
		return nil, ErrInvalidHTTP10RequestLine
	}
	wire := make([]byte, 0, fixedWidth+len(target))
	wire = append(wire, method...)
	wire = append(wire, ' ')
	wire = append(wire, target...)
	wire = append(wire, http10RequestLineSuffix...)
	return wire, nil
}
