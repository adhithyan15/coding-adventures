// Package tfv implements TFV v1, the line-oriented corpus transport of TF01
// section 2: typed value AST, strict parser, canonical encoder, IEEE-754
// canonical float64 bit equality, and deep equality.
//
// # The format in one screen
//
//	tfv 1
//	# comment
//	<id> R<n> K<field> <value> K<field> <value> ...
//
// A value is one of eight kinds in prefix notation:
//
//	N                       null
//	T / F                   true / false
//	I<int>                  canonical decimal integer, up to 1000 digits
//	D<16 hex>               IEEE-754 float64 bit pattern, lowercase
//	X<hex>                  bytes as even-length lowercase hex
//	S<hex>                  UTF-8 text as even-length lowercase hex
//	L<n> v1 ... vn          ordered list
//	M<n> k1 v1 ... kn vn    ordered map; no two keys deep-equal
//
// Tokens are separated by exactly one ASCII space.  There is exactly one
// canonical spelling for every accepted record, so ParseFile followed by
// EncodeFile reproduces accepted record lines byte for byte.
//
// Worked example:
//
//	"tfv 1\nr R1 Kop S706274 Kdata XFF\n"  -> fails (uppercase hex)
//	"tfv 1\nr R1 Kv I-0\n"                 -> fails (-0 is non-canonical)
//	"tfv 1\nr R1 Kv D8000000000000000\n"   -> F64(-0.0), distinct from +0.0
package tfv

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"math/big"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"
)

const (
	// Header is the exact first line of every TFV file.
	Header = "tfv 1"
	// MaxDepth is the deepest container nesting accepted (outermost is 1).
	MaxDepth = 64
	// MaxIntDigits bounds the digits of an integer token (sign excluded).
	MaxIntDigits = 1000
	// MaxInputBytes bounds the size of a document.
	MaxInputBytes = 1 << 20
	// CanonicalNaNBits is the quiet NaN bit pattern used when comparing NaNs.
	CanonicalNaNBits uint64 = 0x7ff8_0000_0000_0000
)

// ErrInvalid wraps every rejection, so callers can use errors.Is.
var ErrInvalid = errors.New("invalid TFV")

// ParseError describes why a TFV v1 document or value was rejected, with an
// optional 1-based line number.  It always unwraps to ErrInvalid.
type ParseError struct {
	Line    int
	Message string
}

func (e *ParseError) Error() string {
	if e.Line > 0 {
		return fmt.Sprintf("%s: line %d: %s", ErrInvalid, e.Line, e.Message)
	}
	return fmt.Sprintf("%s: %s", ErrInvalid, e.Message)
}

// Unwrap returns ErrInvalid so errors.Is(err, ErrInvalid) matches.
func (e *ParseError) Unwrap() error { return ErrInvalid }

func reject(line int, format string, args ...any) error {
	return &ParseError{Line: line, Message: fmt.Sprintf(format, args...)}
}

// q quotes a fragment of the input for an error message, clipped so a hostile
// megabyte-long token cannot become a megabyte-long error.
func q(s string) string {
	const limit = 64
	if len(s) > limit {
		return strconv.Quote(s[:limit]) + "..."
	}
	return strconv.Quote(s)
}

// ---------------------------------------------------------------------------
// Typed Value AST
// ---------------------------------------------------------------------------

// ValueKind identifies which of the eight TFV v1 variants a Value holds.
type ValueKind uint8

const (
	KindNull ValueKind = iota
	KindBool
	KindInt
	KindF64
	KindBytes
	KindText
	KindList
	KindMap
)

// String returns the human-readable TFV kind name.
func (k ValueKind) String() string {
	switch k {
	case KindNull:
		return "null"
	case KindBool:
		return "bool"
	case KindInt:
		return "int"
	case KindF64:
		return "f64"
	case KindBytes:
		return "bytes"
	case KindText:
		return "text"
	case KindList:
		return "list"
	case KindMap:
		return "map"
	default:
		return fmt.Sprintf("ValueKind(%d)", k)
	}
}

// Entry is one key/value pair inside a TFV map.
type Entry struct {
	Key   Value
	Value Value
}

// Value is an immutable TFV v1 value.  The zero value is Null.
type Value struct {
	kind     ValueKind
	boolVal  bool
	intVal   *big.Int
	f64Bits  uint64
	bytesVal []byte
	textVal  string
	listVal  []Value
	mapVal   []Entry
}

// Null returns the TFV null value (`N`).
func Null() Value { return Value{kind: KindNull} }

// Bool returns a TFV boolean value (`T` or `F`).
func Bool(b bool) Value { return Value{kind: KindBool, boolVal: b} }

// Int returns a TFV arbitrary-precision integer value (`I<int>`).  The input is
// cloned so caller mutations cannot affect the Value.  Panics if n is nil.
func Int(n *big.Int) Value {
	if n == nil {
		panic("tfv.Int: nil *big.Int")
	}
	return Value{kind: KindInt, intVal: new(big.Int).Set(n)}
}

// Int64 returns a TFV integer from an int64.
func Int64(n int64) Value { return Value{kind: KindInt, intVal: big.NewInt(n)} }

// Uint64 returns a TFV integer from a uint64.
func Uint64(n uint64) Value { return Value{kind: KindInt, intVal: new(big.Int).SetUint64(n)} }

// IntFromString parses a canonical TFV integer decimal string (no `I` prefix,
// at most MaxIntDigits digits, never `-0`).
func IntFromString(s string) (Value, error) {
	if err := validInt(s); err != nil {
		return Value{}, reject(0, "%v", err)
	}
	n, ok := new(big.Int).SetString(s, 10)
	if !ok {
		return Value{}, reject(0, "invalid integer %s", q(s))
	}
	return Value{kind: KindInt, intVal: n}, nil
}

// F64Bits returns a TFV float64 from its exact IEEE-754 64-bit pattern.
func F64Bits(bits uint64) Value { return Value{kind: KindF64, f64Bits: bits} }

// F64 returns a TFV float64 preserving exact IEEE-754 bits (including -0.0).
func F64(f float64) Value { return F64Bits(math.Float64bits(f)) }

// Bytes returns a TFV byte-string value (`X<hex>`), cloning b.
func Bytes(b []byte) Value {
	cp := make([]byte, len(b))
	copy(cp, b)
	return Value{kind: KindBytes, bytesVal: cp}
}

// Text returns a TFV text value (`S<hex>`).
func Text(s string) Value { return Value{kind: KindText, textVal: s} }

// List returns a TFV list value (`L<n> ...`), cloning the slice.
func List(items ...Value) Value {
	cp := make([]Value, len(items))
	copy(cp, items)
	return Value{kind: KindList, listVal: cp}
}

// Map returns a TFV map value (`M<n> ...`), cloning the slice.  Callers that
// need duplicate-key checking on construction should use NewMap.
func Map(entries ...Entry) Value {
	cp := make([]Entry, len(entries))
	copy(cp, entries)
	return Value{kind: KindMap, mapVal: cp}
}

// NewMap constructs a TFV map value and rejects duplicate deep-equal keys.
func NewMap(entries []Entry) (Value, error) {
	for i := range entries {
		for j := 0; j < i; j++ {
			if ValuesEqual(entries[j].Key, entries[i].Key) {
				return Value{}, reject(0, "map has two deep-equal keys")
			}
		}
	}
	return Map(entries...), nil
}

// Kind returns this value's TFV kind.
func (v Value) Kind() ValueKind { return v.kind }

// AsBool returns the boolean payload if v has KindBool.
func (v Value) AsBool() (bool, bool) {
	if v.kind != KindBool {
		return false, false
	}
	return v.boolVal, true
}

// AsInt returns a fresh copy of the *big.Int payload if v has KindInt.
func (v Value) AsInt() (*big.Int, bool) {
	if v.kind != KindInt {
		return nil, false
	}
	if v.intVal == nil {
		return big.NewInt(0), true
	}
	return new(big.Int).Set(v.intVal), true
}

// AsInt64 returns the int64 payload if v has KindInt and fits in int64.
func (v Value) AsInt64() (int64, bool) {
	if v.kind != KindInt || v.intVal == nil || !v.intVal.IsInt64() {
		return 0, false
	}
	return v.intVal.Int64(), true
}

// AsUint64 returns the uint64 payload if v has KindInt and fits in uint64.
func (v Value) AsUint64() (uint64, bool) {
	if v.kind != KindInt || v.intVal == nil || !v.intVal.IsUint64() {
		return 0, false
	}
	return v.intVal.Uint64(), true
}

// AsF64Bits returns the raw IEEE-754 bit pattern if v has KindF64.
func (v Value) AsF64Bits() (uint64, bool) {
	if v.kind != KindF64 {
		return 0, false
	}
	return v.f64Bits, true
}

// AsF64 returns the float64 payload if v has KindF64.
func (v Value) AsF64() (float64, bool) {
	if v.kind != KindF64 {
		return 0, false
	}
	return math.Float64frombits(v.f64Bits), true
}

// AsBytes returns a fresh copy of the byte slice if v has KindBytes.
func (v Value) AsBytes() ([]byte, bool) {
	if v.kind != KindBytes {
		return nil, false
	}
	cp := make([]byte, len(v.bytesVal))
	copy(cp, v.bytesVal)
	return cp, true
}

// AsText returns the string payload if v has KindText.
func (v Value) AsText() (string, bool) {
	if v.kind != KindText {
		return "", false
	}
	return v.textVal, true
}

// AsList returns a fresh copy of the element slice if v has KindList.
func (v Value) AsList() ([]Value, bool) {
	if v.kind != KindList {
		return nil, false
	}
	return slices.Clone(v.listVal), true
}

// AsMap returns a fresh copy of the entry slice if v has KindMap.
func (v Value) AsMap() ([]Entry, bool) {
	if v.kind != KindMap {
		return nil, false
	}
	return slices.Clone(v.mapVal), true
}

// String renders v in canonical TFV v1 notation.
func (v Value) String() string { return EncodeValue(v) }

// Field is a named field inside a TFV record, preserving written order.
type Field struct {
	Name  string
	Value Value
}

// Record is one decoded line of a TFV v1 file.
type Record struct {
	ID     string
	Fields []Field
}

// Field returns the value for name if present in r.
func (r Record) Field(name string) (Value, bool) {
	for _, f := range r.Fields {
		if f.Name == name {
			return f.Value, true
		}
	}
	return Value{}, false
}

// ---------------------------------------------------------------------------
// Validation & Strict Parser
// ---------------------------------------------------------------------------

// Validate returns nil when text is a well-formed TFV v1 document and an error
// wrapping ErrInvalid otherwise.  It never panics and reserves no memory from a
// count in the input.
func Validate(text string) error {
	_, err := ParseFile(text)
	return err
}

// ParseFile strictly parses a TFV v1 document into ordered records.  Any
// violation of TF01 section 2 returns a *ParseError wrapping ErrInvalid.
func ParseFile(text string) ([]Record, error) {
	if len(text) > MaxInputBytes {
		return nil, reject(0, "input of %d bytes exceeds %d", len(text), MaxInputBytes)
	}
	if !utf8.ValidString(text) {
		return nil, reject(0, "document is not valid UTF-8")
	}
	lines := strings.Split(text, "\n")
	if lines[len(lines)-1] == "" {
		lines = lines[:len(lines)-1] // the final newline is optional
	}
	if len(lines) == 0 || lines[0] != Header {
		return nil, reject(1, "the first line must be exactly %q", Header)
	}
	records := make([]Record, 0)
	seenIDs := make(map[string]bool)
	for i, line := range lines[1:] {
		lineNo := i + 2
		if line == "" || line[0] == '#' {
			continue // blank and comment lines are skipped whole
		}
		rec, err := parseRecord(line)
		if err != nil {
			return nil, reject(lineNo, "%v", err)
		}
		if seenIDs[rec.ID] {
			return nil, reject(lineNo, "duplicate record id %s", q(rec.ID))
		}
		seenIDs[rec.ID] = true
		records = append(records, rec)
	}
	return records, nil
}

func isIDByte(c byte) bool {
	return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' ||
		c == '.' || c == '_' || c == '/' || c == '-'
}

func validID(s string) bool {
	if s == "" {
		return false
	}
	for i := 0; i < len(s); i++ {
		if !isIDByte(s[i]) {
			return false
		}
	}
	return true
}

func validFieldName(s string) bool {
	if s == "" || s[0] < 'a' || s[0] > 'z' {
		return false
	}
	for i := 1; i < len(s); i++ {
		c := s[i]
		if !(c >= 'a' && c <= 'z' || c >= '0' && c <= '9' || c == '_') {
			return false
		}
	}
	return true
}

type reader struct {
	tokens []string
	pos    int
}

func (r *reader) next() (string, error) {
	if r.pos >= len(r.tokens) {
		return "", errors.New("record ends early")
	}
	tok := r.tokens[r.pos]
	r.pos++
	return tok, nil
}

func parseRecord(line string) (Record, error) {
	if strings.ContainsRune(line, '\r') {
		return Record{}, errors.New("carriage return in a record line")
	}
	tokens := strings.Split(line, " ")
	for _, t := range tokens {
		if t == "" {
			return Record{}, errors.New("leading, trailing or doubled space")
		}
	}
	if len(tokens) < 2 {
		return Record{}, errors.New("a record needs an id and R<n>")
	}
	id := tokens[0]
	if !validID(id) {
		return Record{}, fmt.Errorf("bad record id %s", q(id))
	}
	if tokens[1][0] != 'R' {
		return Record{}, fmt.Errorf("expected R<n>, got %s", q(tokens[1]))
	}
	count, err := canonicalNat(tokens[1][1:])
	if err != nil {
		return Record{}, fmt.Errorf("R count: %w", err)
	}
	r := &reader{tokens: tokens[2:]}
	seen := make(map[string]bool)
	fields := make([]Field, 0)
	for i := 0; i < count; i++ {
		keyTok, err := r.next()
		if err != nil {
			return Record{}, err
		}
		if keyTok[0] != 'K' || !validFieldName(keyTok[1:]) {
			return Record{}, fmt.Errorf("bad field key %s", q(keyTok))
		}
		name := keyTok[1:]
		if seen[name] {
			return Record{}, fmt.Errorf("duplicate field %s", q(name))
		}
		seen[name] = true
		val, err := r.value(0)
		if err != nil {
			return Record{}, err
		}
		fields = append(fields, Field{Name: name, Value: val})
	}
	if r.pos != len(r.tokens) {
		return Record{}, errors.New("trailing tokens after the last field")
	}
	return Record{ID: id, Fields: fields}, nil
}

// canonicalNat parses 0 or digits without a leading zero.  The result is
// bounded so no allocation depends on an untrusted count.
func canonicalNat(s string) (int, error) {
	if s == "" {
		return 0, errors.New("empty count")
	}
	for i := 0; i < len(s); i++ {
		if s[i] < '0' || s[i] > '9' {
			return 0, fmt.Errorf("non-digit in count %s", q(s))
		}
	}
	if len(s) > 1 && s[0] == '0' {
		return 0, fmt.Errorf("leading zero in count %s", q(s))
	}
	if len(s) > 9 {
		return 0, fmt.Errorf("count %s too large", q(s))
	}
	n := 0
	for i := 0; i < len(s); i++ {
		n = n*10 + int(s[i]-'0')
	}
	return n, nil
}

func lowerHexBytes(s string) ([]byte, bool) {
	if len(s)%2 != 0 {
		return nil, false
	}
	out := make([]byte, len(s)/2)
	for i := 0; i < len(s); i += 2 {
		hi, ok1 := hexVal(s[i])
		lo, ok2 := hexVal(s[i+1])
		if !ok1 || !ok2 {
			return nil, false
		}
		out[i/2] = hi<<4 | lo
	}
	return out, true
}

func hexVal(c byte) (byte, bool) {
	switch {
	case c >= '0' && c <= '9':
		return c - '0', true
	case c >= 'a' && c <= 'f':
		return c - 'a' + 10, true
	}
	return 0, false
}

func validInt(body string) error {
	digits := strings.TrimPrefix(body, "-")
	neg := len(digits) != len(body)
	if digits == "" {
		return errors.New("empty integer")
	}
	for i := 0; i < len(digits); i++ {
		if digits[i] < '0' || digits[i] > '9' {
			return fmt.Errorf("non-digit in integer %s", q(body))
		}
	}
	if digits[0] == '0' && (len(digits) > 1 || neg) {
		return fmt.Errorf("non-canonical integer %s", q(body))
	}
	if len(digits) > MaxIntDigits {
		return fmt.Errorf("integer of %d digits exceeds %d", len(digits), MaxIntDigits)
	}
	return nil
}

func (r *reader) value(depth int) (Value, error) {
	tok, err := r.next()
	if err != nil {
		return Value{}, err
	}
	tag, body := tok[0], tok[1:]
	switch tag {
	case 'N', 'T', 'F':
		if body != "" {
			return Value{}, fmt.Errorf("unexpected body in %s", q(tok))
		}
		switch tag {
		case 'N':
			return Null(), nil
		case 'T':
			return Bool(true), nil
		default:
			return Bool(false), nil
		}
	case 'I':
		if err := validInt(body); err != nil {
			return Value{}, err
		}
		n, ok := new(big.Int).SetString(body, 10)
		if !ok {
			return Value{}, fmt.Errorf("malformed integer %s", q(tok))
		}
		return Value{kind: KindInt, intVal: n}, nil
	case 'D':
		raw, ok := lowerHexBytes(body)
		if len(body) != 16 || !ok {
			return Value{}, fmt.Errorf("float needs exactly 16 lowercase hex digits: %s", q(tok))
		}
		return F64Bits(binary.BigEndian.Uint64(raw)), nil
	case 'X':
		raw, ok := lowerHexBytes(body)
		if !ok {
			return Value{}, fmt.Errorf("bytes need even-length lowercase hex: %s", q(tok))
		}
		return Value{kind: KindBytes, bytesVal: raw}, nil
	case 'S':
		raw, ok := lowerHexBytes(body)
		if !ok {
			return Value{}, fmt.Errorf("text needs even-length lowercase hex: %s", q(tok))
		}
		if !utf8.Valid(raw) {
			return Value{}, fmt.Errorf("text is not strict UTF-8: %s", q(tok))
		}
		return Text(string(raw)), nil
	case 'L', 'M':
		if depth+1 > MaxDepth {
			return Value{}, fmt.Errorf("nesting deeper than %d", MaxDepth)
		}
		count, err := canonicalNat(body)
		if err != nil {
			return Value{}, fmt.Errorf("%c count: %w", tag, err)
		}
		if tag == 'L' {
			items := make([]Value, 0)
			for i := 0; i < count; i++ {
				item, err := r.value(depth + 1)
				if err != nil {
					return Value{}, err
				}
				items = append(items, item)
			}
			return Value{kind: KindList, listVal: items}, nil
		}
		entries := make([]Entry, 0)
		for i := 0; i < count; i++ {
			k, err := r.value(depth + 1)
			if err != nil {
				return Value{}, err
			}
			v, err := r.value(depth + 1)
			if err != nil {
				return Value{}, err
			}
			for _, existing := range entries {
				if ValuesEqual(existing.Key, k) {
					return Value{}, errors.New("duplicate map key")
				}
			}
			entries = append(entries, Entry{Key: k, Value: v})
		}
		return Value{kind: KindMap, mapVal: entries}, nil
	}
	return Value{}, fmt.Errorf("unknown tag in %s", q(tok))
}

// ---------------------------------------------------------------------------
// Canonical Encoder
// ---------------------------------------------------------------------------

// EncodeValue renders v in canonical TFV v1 notation (for example, `L2 I1 S61`).
func EncodeValue(v Value) string {
	var b strings.Builder
	encodeValueInto(v, &b)
	return b.String()
}

func encodeValueInto(v Value, b *strings.Builder) {
	if b.Len() > 0 {
		b.WriteByte(' ')
	}
	switch v.kind {
	case KindNull:
		b.WriteByte('N')
	case KindBool:
		if v.boolVal {
			b.WriteByte('T')
		} else {
			b.WriteByte('F')
		}
	case KindInt:
		b.WriteByte('I')
		if v.intVal == nil {
			b.WriteByte('0')
		} else {
			b.WriteString(v.intVal.String())
		}
	case KindF64:
		fmt.Fprintf(b, "D%016x", v.f64Bits)
	case KindBytes:
		b.WriteByte('X')
		writeLowerHex(b, v.bytesVal)
	case KindText:
		b.WriteByte('S')
		writeLowerHex(b, []byte(v.textVal))
	case KindList:
		fmt.Fprintf(b, "L%d", len(v.listVal))
		for _, item := range v.listVal {
			encodeValueInto(item, b)
		}
	case KindMap:
		fmt.Fprintf(b, "M%d", len(v.mapVal))
		for _, entry := range v.mapVal {
			encodeValueInto(entry.Key, b)
			encodeValueInto(entry.Value, b)
		}
	}
}

func writeLowerHex(b *strings.Builder, data []byte) {
	const digits = "0123456789abcdef"
	for _, x := range data {
		b.WriteByte(digits[x>>4])
		b.WriteByte(digits[x&0x0f])
	}
}

func validateValueForEncode(v Value, depth int) error {
	switch v.kind {
	case KindNull, KindBool, KindF64, KindBytes:
		return nil
	case KindInt:
		text := "0"
		if v.intVal != nil {
			text = v.intVal.String()
		}
		return validInt(text)
	case KindText:
		if !utf8.ValidString(v.textVal) {
			return errors.New("text is not valid UTF-8")
		}
		return nil
	case KindList:
		if depth+1 > MaxDepth {
			return fmt.Errorf("nesting deeper than %d", MaxDepth)
		}
		for _, item := range v.listVal {
			if err := validateValueForEncode(item, depth+1); err != nil {
				return err
			}
		}
		return nil
	case KindMap:
		if depth+1 > MaxDepth {
			return fmt.Errorf("nesting deeper than %d", MaxDepth)
		}
		for i, entry := range v.mapVal {
			if err := validateValueForEncode(entry.Key, depth+1); err != nil {
				return err
			}
			if err := validateValueForEncode(entry.Value, depth+1); err != nil {
				return err
			}
			for j := 0; j < i; j++ {
				if ValuesEqual(v.mapVal[j].Key, entry.Key) {
					return errors.New("duplicate map key")
				}
			}
		}
		return nil
	default:
		return fmt.Errorf("unknown value kind %v", v.kind)
	}
}

// EncodeRecord encodes one Record as a canonical TFV v1 line (without trailing
// newline), rejecting invalid IDs, field names, duplicate fields, oversized
// integers, invalid UTF-8, nesting > MaxDepth, or duplicate map keys.
func EncodeRecord(r Record) (string, error) {
	if !validID(r.ID) {
		return "", reject(0, "bad record id %s", q(r.ID))
	}
	seen := make(map[string]bool, len(r.Fields))
	var b strings.Builder
	fmt.Fprintf(&b, "%s R%d", r.ID, len(r.Fields))
	for _, f := range r.Fields {
		if !validFieldName(f.Name) {
			return "", reject(0, "bad field name %s", q(f.Name))
		}
		if seen[f.Name] {
			return "", reject(0, "duplicate field %s", q(f.Name))
		}
		seen[f.Name] = true
		if err := validateValueForEncode(f.Value, 0); err != nil {
			return "", reject(0, "field %s: %v", q(f.Name), err)
		}
		fmt.Fprintf(&b, " K%s", f.Name)
		encodeValueInto(f.Value, &b)
	}
	return b.String(), nil
}

// EncodeFile encodes records into a complete canonical TFV v1 document ending
// with `\n`, rejecting duplicate record IDs or invalid records.
func EncodeFile(records []Record) (string, error) {
	seenIDs := make(map[string]bool, len(records))
	var b strings.Builder
	b.WriteString(Header)
	b.WriteByte('\n')
	for i, r := range records {
		if seenIDs[r.ID] {
			return "", reject(i+2, "duplicate record id %s", q(r.ID))
		}
		seenIDs[r.ID] = true
		line, err := EncodeRecord(r)
		if err != nil {
			return "", err
		}
		b.WriteString(line)
		b.WriteByte('\n')
	}
	return b.String(), nil
}

// ---------------------------------------------------------------------------
// Canonical Float64 & Deep Equality (TF01 §3.1)
// ---------------------------------------------------------------------------

// CanonicalF64Bits normalises every IEEE-754 NaN bit pattern to
// CanonicalNaNBits (0x7ff8000000000000) while leaving every non-NaN bit
// pattern untouched, so -0.0 (0x8000000000000000) stays distinct from +0.0.
func CanonicalF64Bits(bits uint64) uint64 {
	exponent := (bits >> 52) & 0x7ff
	mantissa := bits & ((uint64(1) << 52) - 1)
	if exponent == 0x7ff && mantissa != 0 {
		return CanonicalNaNBits
	}
	return bits
}

// ValuesEqual reports whether a and b are deep-equal under TF01 section 3.1:
//
//   - null == null, bool == bool
//   - int: exact mathematical equality (*big.Int Cmp == 0)
//   - f64: exact bit equality after CanonicalF64Bits (-0 != +0, all NaNs equal)
//   - bytes, text: same kind and identical sequence (bytes never equal text)
//   - list: same length and pairwise ValuesEqual
//   - map: same length, entry order ignored, every key uniquely matched by a
//     ValuesEqual key in the other map with a ValuesEqual value
//   - distinct kinds: never equal
func ValuesEqual(a, b Value) bool {
	if a.kind != b.kind {
		return false
	}
	switch a.kind {
	case KindNull:
		return true
	case KindBool:
		return a.boolVal == b.boolVal
	case KindInt:
		ai, bi := a.intVal, b.intVal
		if ai == nil {
			ai = big.NewInt(0)
		}
		if bi == nil {
			bi = big.NewInt(0)
		}
		return ai.Cmp(bi) == 0
	case KindF64:
		return CanonicalF64Bits(a.f64Bits) == CanonicalF64Bits(b.f64Bits)
	case KindBytes:
		return bytes.Equal(a.bytesVal, b.bytesVal)
	case KindText:
		return a.textVal == b.textVal
	case KindList:
		if len(a.listVal) != len(b.listVal) {
			return false
		}
		for i := range a.listVal {
			if !ValuesEqual(a.listVal[i], b.listVal[i]) {
				return false
			}
		}
		return true
	case KindMap:
		if len(a.mapVal) != len(b.mapVal) {
			return false
		}
		// Match each entry in a to a unique entry in b so duplicate keys in a
		// hand-built Value cannot falsely match one key in b.
		used := make([]bool, len(b.mapVal))
		for _, ea := range a.mapVal {
			matched := -1
			for j, eb := range b.mapVal {
				if ValuesEqual(ea.Key, eb.Key) {
					if matched >= 0 || used[j] {
						return false
					}
					matched = j
				}
			}
			if matched < 0 || !ValuesEqual(ea.Value, b.mapVal[matched].Value) {
				return false
			}
			used[matched] = true
		}
		return true
	default:
		return false
	}
}
