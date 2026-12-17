package siteinputs

import (
	"strings"
	"unicode/utf16"
	"unicode/utf8"
)

// declarationScanner owns no input copy and advances only within the bounded span.
type declarationScanner struct {
	raw []byte
	pos int
}

func (s *declarationScanner) whitespace() {
	for s.pos < len(s.raw) {
		switch s.raw[s.pos] {
		case ' ', '\t', '\n', '\r':
			s.pos++
		default:
			return
		}
	}
}

func (s *declarationScanner) hex4() (uint16, bool) {
	if s.pos+4 > len(s.raw) {
		return 0, false
	}
	var n uint16
	for _, c := range s.raw[s.pos : s.pos+4] {
		n <<= 4
		switch {
		case c >= '0' && c <= '9':
			n += uint16(c - '0')
		case c >= 'a' && c <= 'f':
			n += uint16(c - 'a' + 10)
		case c >= 'A' && c <= 'F':
			n += uint16(c - 'A' + 10)
		default:
			return 0, false
		}
	}
	s.pos += 4
	return n, true
}

// quotedString validates JSON string syntax and returns an owned decoded value.
func (s *declarationScanner) quotedString() (string, error) {
	if s.pos >= len(s.raw) || s.raw[s.pos] != '"' {
		return "", inputError("SITE_INPUT_JSON_INVALID")
	}
	s.pos++
	var out strings.Builder
	for s.pos < len(s.raw) {
		c := s.raw[s.pos]
		s.pos++
		if c == '"' {
			return out.String(), nil
		}
		if c < 0x20 {
			return "", inputError("SITE_INPUT_JSON_INVALID")
		}
		if c == '\\' {
			if s.pos >= len(s.raw) {
				return "", inputError("SITE_INPUT_JSON_INVALID")
			}
			e := s.raw[s.pos]
			s.pos++
			switch e {
			case '"', '\\', '/':
				out.WriteByte(e)
			case 'b':
				out.WriteByte('\b')
			case 'f':
				out.WriteByte('\f')
			case 'n':
				out.WriteByte('\n')
			case 'r':
				out.WriteByte('\r')
			case 't':
				out.WriteByte('\t')
			case 'u':
				hi, ok := s.hex4()
				if !ok {
					return "", inputError("SITE_INPUT_JSON_INVALID")
				}
				r := rune(hi)
				if hi >= 0xD800 && hi <= 0xDBFF {
					if s.pos+2 > len(s.raw) || s.raw[s.pos] != '\\' || s.raw[s.pos+1] != 'u' {
						return "", inputError("SITE_INPUT_JSON_INVALID")
					}
					s.pos += 2
					lo, ok := s.hex4()
					if !ok || lo < 0xDC00 || lo > 0xDFFF {
						return "", inputError("SITE_INPUT_JSON_INVALID")
					}
					r = utf16.DecodeRune(r, rune(lo))
				} else if hi >= 0xDC00 && hi <= 0xDFFF {
					return "", inputError("SITE_INPUT_JSON_INVALID")
				}
				if r == 0 {
					return "", inputError("SITE_INPUT_JSON_INVALID")
				}
				out.WriteRune(r)
			default:
				return "", inputError("SITE_INPUT_JSON_INVALID")
			}
			continue
		}
		if c < utf8.RuneSelf {
			out.WriteByte(c)
			continue
		}
		s.pos--
		r, size := utf8.DecodeRune(s.raw[s.pos:])
		if r == utf8.RuneError && size == 1 {
			return "", inputError("SITE_INPUT_JSON_INVALID")
		}
		out.Write(s.raw[s.pos : s.pos+size])
		s.pos += size
	}
	return "", inputError("SITE_INPUT_JSON_INVALID")
}

// numberToken scans RFC 8259 numbers. The two declaration-version exceptions
// are retained as raw tokens so schema validation can classify them later.
func (s *declarationScanner) numberToken(versionSlot bool) (string, error) {
	// The version slot preserves only its specified +1/01 anomaly tokens for
	// later declaration-malformed classification; generic JSON stays RFC strict.
	start := s.pos
	if versionSlot && s.pos < len(s.raw) && s.raw[s.pos] == '+' {
		s.pos++
		first := s.pos
		for s.pos < len(s.raw) && s.raw[s.pos] >= '0' && s.raw[s.pos] <= '9' {
			s.pos++
		}
		if first == s.pos {
			return "", inputError("SITE_INPUT_JSON_INVALID")
		}
		return string(s.raw[start:s.pos]), nil
	}
	if versionSlot && s.pos+1 < len(s.raw) && s.raw[s.pos] == '0' && s.raw[s.pos+1] >= '0' && s.raw[s.pos+1] <= '9' {
		s.pos += 2
		for s.pos < len(s.raw) && s.raw[s.pos] >= '0' && s.raw[s.pos] <= '9' {
			s.pos++
		}
		return string(s.raw[start:s.pos]), nil
	}
	if s.pos < len(s.raw) && s.raw[s.pos] == '-' {
		s.pos++
	}
	if s.pos >= len(s.raw) {
		return "", inputError("SITE_INPUT_JSON_INVALID")
	}
	if s.raw[s.pos] == '0' {
		s.pos++
	} else if s.raw[s.pos] >= '1' && s.raw[s.pos] <= '9' {
		for s.pos < len(s.raw) && s.raw[s.pos] >= '0' && s.raw[s.pos] <= '9' {
			s.pos++
		}
	} else {
		return "", inputError("SITE_INPUT_JSON_INVALID")
	}
	if s.pos < len(s.raw) && s.raw[s.pos] == '.' {
		s.pos++
		first := s.pos
		for s.pos < len(s.raw) && s.raw[s.pos] >= '0' && s.raw[s.pos] <= '9' {
			s.pos++
		}
		if first == s.pos {
			return "", inputError("SITE_INPUT_JSON_INVALID")
		}
	}
	if s.pos < len(s.raw) && (s.raw[s.pos] == 'e' || s.raw[s.pos] == 'E') {
		s.pos++
		if s.pos < len(s.raw) && (s.raw[s.pos] == '+' || s.raw[s.pos] == '-') {
			s.pos++
		}
		first := s.pos
		for s.pos < len(s.raw) && s.raw[s.pos] >= '0' && s.raw[s.pos] <= '9' {
			s.pos++
		}
		if first == s.pos {
			return "", inputError("SITE_INPUT_JSON_INVALID")
		}
	}
	return string(s.raw[start:s.pos]), nil
}

// value validates and discards one complete JSON value. depth counts the
// enclosing containers; opening depth 65 is rejected before descent.
func (s *declarationScanner) value(depth int) error {
	s.whitespace()
	if s.pos >= len(s.raw) {
		return inputError("SITE_INPUT_JSON_INVALID")
	}
	switch c := s.raw[s.pos]; c {
	case '"':
		_, err := s.quotedString()
		return err
	case '{', '[':
		return s.container(depth)
	case 't':
		if strings.HasPrefix(string(s.raw[s.pos:]), "true") {
			s.pos += 4
			return nil
		}
	case 'f':
		if strings.HasPrefix(string(s.raw[s.pos:]), "false") {
			s.pos += 5
			return nil
		}
	case 'n':
		if strings.HasPrefix(string(s.raw[s.pos:]), "null") {
			s.pos += 4
			return nil
		}
	default:
		if c == '-' || (c >= '0' && c <= '9') {
			_, err := s.numberToken(false)
			return err
		}
	}
	return inputError("SITE_INPUT_JSON_INVALID")
}

func (s *declarationScanner) container(parentDepth int) error {
	// Reject before descending: the top object is depth one and no recursive
	// call is made for a container whose depth would exceed the contract limit.
	if parentDepth >= 64 {
		return inputError("SITE_INPUT_JSON_DEPTH")
	}
	open := s.raw[s.pos]
	close := byte('}')
	if open == '[' {
		close = ']'
	}
	s.pos++
	s.whitespace()
	if s.pos < len(s.raw) && s.raw[s.pos] == close {
		s.pos++
		return nil
	}
	keys := make(map[string]struct{})
	members := 0
	for {
		s.whitespace()
		if open == '{' {
			key, err := s.quotedString()
			if err != nil {
				return err
			}
			if _, ok := keys[key]; ok {
				return inputError("SITE_INPUT_JSON_DUPLICATE_KEY")
			}
			keys[key] = struct{}{}
			members++
			if members > 65536 {
				return inputError("SITE_INPUT_JSON_INVALID")
			}
			s.whitespace()
			if s.pos >= len(s.raw) || s.raw[s.pos] != ':' {
				return inputError("SITE_INPUT_JSON_INVALID")
			}
			s.pos++
		}
		if open == '[' {
			members++
		}
		if members > 65536 {
			return inputError("SITE_INPUT_JSON_INVALID")
		}
		if err := s.value(parentDepth + 1); err != nil {
			return err
		}
		s.whitespace()
		if s.pos >= len(s.raw) {
			return inputError("SITE_INPUT_JSON_INVALID")
		}
		if s.raw[s.pos] == close {
			s.pos++
			return nil
		}
		if s.raw[s.pos] != ',' {
			return inputError("SITE_INPUT_JSON_INVALID")
		}
		s.pos++
	}
}

func (s *declarationScanner) arrayStrings() ([]string, int, bool, error) {
	// Retain only the first string while scanning every member for order and type.
	s.pos++
	s.whitespace()
	out := make([]string, 0, 1)
	count := 0
	sorted := true
	previous := ""
	if s.pos < len(s.raw) && s.raw[s.pos] == ']' {
		s.pos++
		return out, 0, true, nil
	}
	for {
		s.whitespace()
		if s.pos >= len(s.raw) || s.raw[s.pos] != '"' {
			if err := s.value(1); err != nil {
				return nil, count, false, err
			}
			return nil, count, false, inputError("SITE_INPUT_DECLARATION_MALFORMED")
		}
		v, e := s.quotedString()
		if e != nil {
			return nil, count, false, e
		}
		if count > 0 && previous >= v {
			sorted = false
		}
		previous = v
		if count == 0 {
			out = append(out, v)
		}
		count++
		s.whitespace()
		if s.pos >= len(s.raw) {
			return nil, count, false, inputError("SITE_INPUT_JSON_INVALID")
		}
		if s.raw[s.pos] == ']' {
			s.pos++
			return out, count, sorted, nil
		}
		if s.raw[s.pos] != ',' {
			return nil, count, false, inputError("SITE_INPUT_JSON_INVALID")
		}
		s.pos++
	}
}

func parseDeclarationJSON(raw []byte) (parsedDeclaration, error) {
	// First pass admits the complete JSON object (including ignored values and
	// their nested duplicate keys) before the closed declaration schema is read.
	var p parsedDeclaration
	s := declarationScanner{raw: raw}
	if !utf8.Valid(raw) || (len(raw) >= 3 && raw[0] == 0xef && raw[1] == 0xbb && raw[2] == 0xbf) {
		return p, inputError("SITE_INPUT_JSON_INVALID")
	}
	s.whitespace()
	if s.pos >= len(raw) || s.raw[s.pos] != '{' {
		return p, inputError("SITE_INPUT_JSON_INVALID")
	}
	s.pos++
	s.whitespace()
	// Six fixed spans avoid building a generic tree for untrusted input.
	keys := []string{"version", "graphKey", "packageRoot", "sourceProfile", "authoredTrees", "authoredFiles"}
	var spans [6][2]int
	var present [6]bool
	seen := map[string]bool{}
	if s.pos < len(raw) && s.raw[s.pos] == '}' {
		s.pos++
	} else {
		for {
			key, e := s.quotedString()
			if e != nil {
				return p, e
			}
			if seen[key] {
				return p, inputError("SITE_INPUT_JSON_DUPLICATE_KEY")
			}
			seen[key] = true
			s.whitespace()
			if s.pos >= len(raw) || s.raw[s.pos] != ':' {
				return p, inputError("SITE_INPUT_JSON_INVALID")
			}
			s.pos++
			s.whitespace()
			start := s.pos
			if key == "version" && (s.pos < len(raw) && (s.raw[s.pos] == '+' || s.raw[s.pos] == '-' || (s.raw[s.pos] >= '0' && s.raw[s.pos] <= '9'))) {
				_, e = s.numberToken(true)
			} else {
				e = s.value(1)
			}
			if e != nil {
				return p, e
			}
			end := s.pos
			for i, k := range keys {
				if k == key {
					present[i] = true
					spans[i] = [2]int{start, end}
					break
				}
			}
			if key != "version" && key != "graphKey" && key != "packageRoot" && key != "sourceProfile" && key != "authoredTrees" && key != "authoredFiles" {
				p.unknown = true
			}
			s.whitespace()
			if s.pos < len(raw) && s.raw[s.pos] == '}' {
				s.pos++
				break
			}
			if s.pos >= len(raw) || s.raw[s.pos] != ',' {
				return p, inputError("SITE_INPUT_JSON_INVALID")
			}
			s.pos++
			s.whitespace()
			if s.pos >= len(raw) || s.raw[s.pos] == '}' {
				return p, inputError("SITE_INPUT_JSON_INVALID")
			}
		}
	}
	s.whitespace()
	if s.pos != len(raw) {
		return p, inputError("SITE_INPUT_JSON_INVALID")
	}
	for i, k := range keys {
		if !present[i] {
			return p, inputError("SITE_INPUT_DECLARATION_MALFORMED")
		}
		lo, hi := spans[i][0], spans[i][1]
		v := declarationScanner{raw: raw[lo:hi]}
		v.whitespace()
		switch k {
		case "version":
			p.versionToken = string(v.raw)
		case "graphKey", "packageRoot", "sourceProfile":
			if v.pos >= len(v.raw) || v.raw[v.pos] != '"' {
				return p, inputError("SITE_INPUT_DECLARATION_MALFORMED")
			}
			x, e := v.quotedString()
			if e != nil {
				return p, inputError("SITE_INPUT_DECLARATION_MALFORMED")
			}
			if k == "graphKey" {
				p.graphKey = x
			} else if k == "packageRoot" {
				p.packageRoot = x
			} else {
				p.sourceProfile = x
			}
		case "authoredTrees", "authoredFiles":
			if v.pos >= len(v.raw) || v.raw[v.pos] != '[' {
				return p, inputError("SITE_INPUT_DECLARATION_MALFORMED")
			}
			a, count, sorted, e := v.arrayStrings()
			if e != nil {
				return p, e
			}
			if !sorted {
				return p, inputError("SITE_INPUT_DECLARATION_MALFORMED")
			}
			if count > 1 {
				p.multipleArrayValues = true
			}
			if k == "authoredTrees" {
				p.authoredTrees = a
			} else {
				p.authoredFiles = a
			}
		}
	}
	return p, nil
}
