package npm

// One strict text rule.  The compiler, the runtime, the coverage reader and
// the checks here each read a file for themselves, and they agree on what it
// says, and on where its lines end, only inside this rule.

import (
	"bytes"
	"errors"
	"strings"
	"unicode/utf8"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// textCode names the failure.
const textCode = "source-text-encoding"

// lineEnds are how the compiler and the coverage reader end lines:
//
//	ends a line          compiler   coverage reader
//	LF, CR LF            yes        yes
//	CR alone             yes        no
//	U+2028, U+2029       yes        no
//
// The compiler's line breaks are exactly those four characters.  U+000B,
// U+000C and U+0085 are not among them, so both sides read them as part of a
// line.  Where the two differ, the source map's line numbers and the reader's
// drift apart, and code that never ran can be counted as covered.

// sourceText refuses a file that different tools could read differently:
// anything but UTF-8 (the compiler also reads UTF-16), a NUL, a byte-order
// mark, and a line end that only some of them honour.
func sourceText(name string, data []byte) error {
	bad := func(what string) error { return errors.New(textCode + ": " + name + " " + what) }
	switch {
	case !utf8.Valid(data):
		return bad("is not UTF-8")
	case bytes.IndexByte(data, 0) >= 0:
		return bad("holds a NUL byte")
	case bytes.ContainsRune(data, '\ufeff'):
		return bad("holds a byte-order mark")
	case bytes.ContainsAny(data, "\u2028\u2029"):
		return bad("holds a U+2028 or U+2029 line separator")
	}
	for i, b := range data {
		if b == '\r' && (i+1 == len(data) || data[i+1] != '\n') {
			return bad("holds a carriage return that ends no CR LF")
		}
	}
	return nil
}

// judgeText applies the rule to one file of the tree.
func judgeText(v *kp.Verdict, name string, data []byte) {
	if err := sourceText(name, data); err != nil {
		v.Fail(textCode, strings.TrimPrefix(err.Error(), textCode+": "))
	}
}
