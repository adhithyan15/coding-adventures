package historicalweb

import "errors"

// ErrInvalidHTTP10ContentLength reports a malformed or out-of-range scalar
// Content-Length value.
var ErrInvalidHTTP10ContentLength = errors.New("invalid HTTP/1.0 Content-Length")

const http10MaxContentLength int64 = 1<<63 - 1

// ParseHTTP10ContentLength parses one bounded decimal value from an HTTP/1.0
// Content-Length field. It does not inspect field names, duplicates, or bodies.
func ParseHTTP10ContentLength(value []byte) (int64, error) {
	start := 0
	end := len(value)
	for start < end && (value[start] == ' ' || value[start] == '\t') {
		start++
	}
	for end > start && (value[end-1] == ' ' || value[end-1] == '\t') {
		end--
	}
	if start == end {
		return 0, ErrInvalidHTTP10ContentLength
	}

	var result int64
	for i := start; i < end; i++ {
		octet := value[i]
		if octet < '0' || octet > '9' {
			return 0, ErrInvalidHTTP10ContentLength
		}
		digit := int64(octet - '0')
		if result > (http10MaxContentLength-digit)/10 {
			return 0, ErrInvalidHTTP10ContentLength
		}
		result = result*10 + digit
	}
	return result, nil
}
