// literals.go -- what a string literal means.
//
// The generic grammar lexer finds where a string token is, but its handling of
// the text is shared by many languages: it drops the backslash of an escape it
// does not know, leaves r"..." and b"..." with their prefix and quotes, and,
// where the token grammar cannot match a triple-quoted string, splits it into
// several shorter strings. Each of those gives a program a value its author did
// not write, with no error (issue #24128).
//
// Starlark's lexer therefore decodes every STRING token itself, from the
// original source text:
//
//	"a\tb"    escapes decoded         -> a<TAB>b
//	r"a\tb"   raw: kept as written    -> a\tb
//	b"..."    bytes are unsupported   -> token type BYTES, which no rule accepts
//	"\q"      unknown escape          -> lexing fails
package starlarklexer

import (
	"fmt"
	"regexp"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/adhithyan15/coding-adventures/code/packages/go/lexer"
)

// A whole triple-quoted literal as the token grammar can match it: the body may
// not contain the quote character unescaped.
var tripleLiterals = map[byte]*regexp.Regexp{
	'"':  regexp.MustCompile(`^"""(?:[^"\\]|\\(?s:.))*"""`),
	'\'': regexp.MustCompile(`^'''(?:[^'\\]|\\(?s:.))*'''`),
}

// decodeStrings returns a hook that replaces the value of every STRING token
// with the string the literal denotes. source must be the text being lexed.
//
// Like the grammar lexer it is attached to, the hook reports bad input by
// panicking.
func decodeStrings(source string) lexer.PostTokenizeHook {
	// Byte offset of the start of each line; token columns are byte based.
	starts := []int{0}
	for i := 0; i < len(source); i++ {
		if source[i] == '\n' {
			starts = append(starts, i+1)
		}
	}
	return func(tokens []lexer.Token) []lexer.Token {
		for i := range tokens {
			t := &tokens[i]
			if t.TypeName != "STRING" {
				continue
			}
			at := starts[t.Line-1] + t.Column - 1
			value, bytes, problem := decodeLiteral(source[at:])
			switch {
			case problem != "":
				panic(&lexer.LexError{Line: t.Line, Column: t.Column, Message: problem})
			case bytes:
				t.TypeName = "BYTES"
			default:
				t.Value = value
			}
		}
		return tokens
	}
}

// decodeLiteral reads the string literal that starts rest.
func decodeLiteral(rest string) (value string, isBytes bool, problem string) {
	raw := false
	for len(rest) > 0 && strings.IndexByte("rRbB", rest[0]) >= 0 {
		isBytes = isBytes || rest[0] == 'b' || rest[0] == 'B'
		raw = raw || rest[0] == 'r' || rest[0] == 'R'
		rest = rest[1:]
	}
	if len(rest) < 2 || (rest[0] != '"' && rest[0] != '\'') {
		return "", false, "malformed string literal"
	}
	quote := rest[0]
	var body string
	if strings.HasPrefix(rest, strings.Repeat(string(quote), 3)) {
		whole := tripleLiterals[quote].FindString(rest)
		if whole == "" {
			return "", false, "unsupported triple-quoted string containing its quote character"
		}
		body = whole[3 : len(whole)-3]
	} else {
		end := 1
		for end < len(rest) && rest[end] != quote {
			if rest[end] == '\n' {
				return "", false, "newline in a single-quoted string; use triple quotes"
			}
			if rest[end] == '\\' {
				end++
			}
			end++
		}
		if end >= len(rest) {
			return "", false, "unterminated string"
		}
		body = rest[1:end]
	}
	if isBytes || raw {
		return body, isBytes, ""
	}
	decoded, bad := unescape(body)
	if bad != "" {
		return "", false, fmt.Sprintf("invalid escape sequence %q", bad)
	}
	return decoded, false, ""
}

var simpleEscapes = map[byte]byte{
	'a': '\a', 'b': '\b', 'f': '\f', 'n': '\n', 'r': '\r', 't': '\t', 'v': '\v',
	'\\': '\\', '\'': '\'', '"': '"',
}

// unescape decodes body. An unknown or malformed escape is returned as bad;
// nothing is passed through or dropped.
//
//	\n \t \r \a \b \f \v \\ \' \"   the usual characters
//	\ooo                            1-3 octal digits, at most \377
//	\xHH \uXXXX \UXXXXXXXX          hexadecimal
func unescape(body string) (decoded, bad string) {
	if !strings.Contains(body, `\`) {
		return body, ""
	}
	var out strings.Builder
	for i := 0; i < len(body); i++ {
		if body[i] != '\\' {
			out.WriteByte(body[i])
			continue
		}
		if i+1 >= len(body) {
			return "", `\`
		}
		i++
		c := body[i]
		if b, ok := simpleEscapes[c]; ok {
			out.WriteByte(b)
			continue
		}
		digits, base := 0, 16
		switch {
		case c >= '0' && c <= '7':
			base = 8
			for digits < 3 && i+digits < len(body) && body[i+digits] >= '0' && body[i+digits] <= '7' {
				digits++
			}
			i--
		case c == 'x':
			digits = 2
		case c == 'u':
			digits = 4
		case c == 'U':
			digits = 8
		default:
			return "", `\` + string(c)
		}
		if i+1+digits > len(body) {
			return "", `\` + string(c)
		}
		n, err := strconv.ParseUint(body[i+1:i+1+digits], base, 32)
		switch {
		case err != nil, base == 8 && n > 0o377, !utf8.ValidRune(rune(n)):
			return "", `\` + string(c)
		case c == 'u' || c == 'U':
			out.WriteRune(rune(n))
		default:
			out.WriteByte(byte(n))
		}
		i += digits
	}
	return out.String(), ""
}
