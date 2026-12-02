package tfv

import (
	"bytes"
	"errors"
	"math"
	"math/big"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestAccepts(t *testing.T) {
	good := map[string]string{
		"header only":            "tfv 1",
		"header only newline":    "tfv 1\n",
		"comments and blanks":    "tfv 1\n\n# a note\r with CR\nr R0\n",
		"scalars":                "tfv 1\nr R5 Ka N Kb T Kc F Kd I-12 Ke I0\n",
		"float":                  "tfv 1\nr R1 Kf D3ff0000000000000\n",
		"bytes and text":         "tfv 1\nr R3 Ka X Kb S Kc S706274\n",
		"nested":                 "tfv 1\nr R1 Kv L2 L0 M1 I1 L1 N\n",
		"same field two records": "tfv 1\na R1 Kx N\nb R1 Kx N\n",
		"id charset":             "tfv 1\nAz09._/-x R0\n",
		"nul and noncharacter":   "tfv 1\nr R2 Ka S00 Kb Sefbfbf\n",
		"bom inside text":        "tfv 1\nr R1 Ka Sefbbbf\n",
	}
	for name, doc := range good {
		if err := Validate(doc); err != nil {
			t.Errorf("%s: unexpected rejection: %v", name, err)
		}
	}
}

func deep(n int) string {
	return strings.Repeat("L1 ", n) + "N"
}

func TestRejects(t *testing.T) {
	bad := map[string]string{
		"empty":               "",
		"lone newline":        "\n",
		"bad header":          "bad header\n",
		"bom header":          "\xef\xbb\xbftfv 1\n",
		"crlf header":         "tfv 1\r\n",
		"uppercase hex":       "tfv 1\nr R1 Kop S706274 Kdata XFF\n",
		"odd hex":             "tfv 1\nr R1 Ka X0\n",
		"minus zero":          "tfv 1\nr R1 Ka I-0\n",
		"leading zero":        "tfv 1\nr R1 Ka I007\n",
		"empty int":           "tfv 1\nr R1 Ka I\n",
		"int sign":            "tfv 1\nr R1 Ka I+1\n",
		"int underscore":      "tfv 1\nr R1 Ka I1_0\n",
		"arabic digit":        "tfv 1\nr R1 Ka I١\n",
		"too many digits":     "tfv 1\nr R1 Ka I1" + strings.Repeat("0", 1000) + "\n",
		"count too big":       "tfv 1\nr R2 Ka N\n",
		"count huge":          "tfv 1\nr R99999999999 Ka N\n",
		"count leading zero":  "tfv 1\nr R01 Ka N\n",
		"count negative":      "tfv 1\nr R-1\n",
		"count empty":         "tfv 1\nr R\n",
		"trailing tokens":     "tfv 1\nr R1 Ka N N\n",
		"double space":        "tfv 1\nr  R1 Ka N\n",
		"trailing space":      "tfv 1\nr R0 \n",
		"leading space":       "tfv 1\n r R0\n",
		"tab":                 "tfv 1\nr\tR0\n",
		"nbsp":                "tfv 1\nr R1 Ka N\n",
		"duplicate field":     "tfv 1\nr R2 Ka N Ka T\n",
		"duplicate id":        "tfv 1\nr R0\n# c\nr R0\n",
		"bad id":              "tfv 1\nr! R0\n",
		"missing R":           "tfv 1\nr K1\n",
		"id only":             "tfv 1\nr\n",
		"bad field name":      "tfv 1\nr R1 KA N\n",
		"field digit first":   "tfv 1\nr R1 K1a N\n",
		"missing K":           "tfv 1\nr R1 a N\n",
		"missing value":       "tfv 1\nr R1 Ka\n",
		"unknown tag":         "tfv 1\nr R1 Ka Z\n",
		"N body":              "tfv 1\nr R1 Ka N1\n",
		"short float":         "tfv 1\nr R1 Ka D3ff\n",
		"upper float":         "tfv 1\nr R1 Ka D3FF0000000000000\n",
		"overlong utf8":       "tfv 1\nr R1 Ka Sc080\n",
		"surrogate utf8":      "tfv 1\nr R1 Ka Seda080\n",
		"beyond unicode":      "tfv 1\nr R1 Ka Sf4908080\n",
		"truncated utf8":      "tfv 1\nr R1 Ka Se2\n",
		"cr in record":        "tfv 1\nr R1 Ka N\r\n",
		"list count":          "tfv 1\nr R1 Ka L2 N\n",
		"list count huge":     "tfv 1\nr R1 Ka L99999999999\n",
		"list leading zero":   "tfv 1\nr R1 Ka L01 N\n",
		"map missing value":   "tfv 1\nr R1 Ka M1 N\n",
		"duplicate map key":   "tfv 1\nr R1 Ka M2 I1 N I1 T\n",
		"duplicate nan keys":  "tfv 1\nr R1 Ka M2 D7ff8000000000000 N D7ff0000000000001 N\n",
		"duplicate list keys": "tfv 1\nr R1 Ka M2 L1 I1 N L1 I1 N\n",
		"depth 65":            "tfv 1\nr R1 Ka " + deep(65) + "\n",
		"invalid utf8 doc":    "tfv 1\n# \xff\n",
		"too large":           "tfv 1\n# " + strings.Repeat("a", MaxInputBytes) + "\n",
	}
	for name, doc := range bad {
		err := Validate(doc)
		if err == nil {
			t.Errorf("%s: accepted %q", name, doc)
			continue
		}
		if !errors.Is(err, ErrInvalid) {
			t.Errorf("%s: error %v does not wrap ErrInvalid", name, err)
		}
	}
}

func TestDepthBoundary(t *testing.T) {
	if err := Validate("tfv 1\nr R1 Ka " + deep(64) + "\n"); err != nil {
		t.Fatalf("depth 64 must be accepted: %v", err)
	}
	if err := Validate("tfv 1\nr R1 Ka M1 I1 " + deep(63) + "\n"); err != nil {
		t.Fatalf("mixed depth 64 must be accepted: %v", err)
	}
	if err := Validate("tfv 1\nr R1 Ka M1 I1 " + deep(64) + "\n"); err == nil {
		t.Fatal("mixed depth 65 must be rejected")
	}
}

func TestIntDigitBoundary(t *testing.T) {
	for _, sign := range []string{"", "-"} {
		ok := "tfv 1\nr R1 Ka I" + sign + "1" + strings.Repeat("0", 999) + "\n"
		if err := Validate(ok); err != nil {
			t.Fatalf("1000 digits must be accepted: %v", err)
		}
	}
}

func TestSignedZeroFloatsAreDistinctKeys(t *testing.T) {
	doc := "tfv 1\nr R1 Ka M2 D0000000000000000 N D8000000000000000 N\n"
	if err := Validate(doc); err != nil {
		t.Fatalf("-0 and +0 are different keys: %v", err)
	}
	inf := "tfv 1\nr R1 Ka M2 D7ff0000000000000 N D7ff0000000000000 N\n"
	if err := Validate(inf); err == nil {
		t.Fatal("equal infinities are duplicate keys")
	}
}

func TestMapKeyOrderIgnoredByDeepEquality(t *testing.T) {
	// Two maps as keys with the same entries in different order are the same key.
	doc := "tfv 1\nr R1 Ka M2 M2 I1 N I2 N N M2 I2 N I1 N N\n"
	if err := Validate(doc); err == nil {
		t.Fatal("maps equal up to entry order are duplicate keys")
	}
}

func TestASTConstructorsAccessorsAndImmutability(t *testing.T) {
	if Null().Kind() != KindNull || (Value{}).Kind() != KindNull {
		t.Fatal("zero Value must be KindNull")
	}
	if KindNull.String() != "null" || KindBool.String() != "bool" || KindInt.String() != "int" ||
		KindF64.String() != "f64" || KindBytes.String() != "bytes" || KindText.String() != "text" ||
		KindList.String() != "list" || KindMap.String() != "map" || !strings.HasPrefix(ValueKind(99).String(), "ValueKind(") {
		t.Fatal("ValueKind.String mismatch")
	}

	b := Bool(true)
	if v, ok := b.AsBool(); !ok || !v {
		t.Fatal("AsBool failed")
	}
	if _, ok := Null().AsBool(); ok {
		t.Fatal("Null.AsBool must be false")
	}

	rawBig := big.NewInt(12345)
	iv := Int(rawBig)
	rawBig.SetInt64(999) // mutate caller input
	gotBig, ok := iv.AsInt()
	if !ok || gotBig.Int64() != 12345 {
		t.Fatalf("Int did not clone input: got %v, ok=%v", gotBig, ok)
	}
	gotBig.SetInt64(777) // mutate returned copy
	gotBig2, _ := iv.AsInt()
	if gotBig2.Int64() != 12345 {
		t.Fatal("AsInt did not return a defensive copy")
	}
	if i64, ok := Int64(-42).AsInt64(); !ok || i64 != -42 {
		t.Fatal("Int64/AsInt64 failed")
	}
	if u64, ok := Uint64(^uint64(0)).AsUint64(); !ok || u64 != ^uint64(0) {
		t.Fatal("Uint64/AsUint64 failed")
	}
	if _, ok := Uint64(^uint64(0)).AsInt64(); ok {
		t.Fatal("uint64 max must not fit int64")
	}
	if _, ok := Int64(-1).AsUint64(); ok {
		t.Fatal("-1 must not fit uint64")
	}
	if _, ok := Null().AsInt(); ok {
		t.Fatal("Null.AsInt must fail")
	}
	if v, err := IntFromString("-0"); err == nil || !errors.Is(err, ErrInvalid) {
		t.Fatalf("IntFromString(-0) = %v, %v", v, err)
	}
	if v, err := IntFromString("42"); err != nil || v.String() != "I42" {
		t.Fatalf("IntFromString(42) = %v, %v", v, err)
	}

	negZero := F64(math.Copysign(0, -1))
	if bits, ok := negZero.AsF64Bits(); !ok || bits != 0x8000000000000000 {
		t.Fatalf("negZero bits = %#x", bits)
	}
	if f, ok := negZero.AsF64(); !ok || !math.Signbit(f) {
		t.Fatal("AsF64 lost -0 signbit")
	}
	if _, ok := Null().AsF64(); ok {
		t.Fatal("Null.AsF64 must fail")
	}
	if _, ok := Null().AsF64Bits(); ok {
		t.Fatal("Null.AsF64Bits must fail")
	}

	rawBytes := []byte{1, 2, 3}
	bv := Bytes(rawBytes)
	rawBytes[0] = 99
	gotBytes, ok := bv.AsBytes()
	if !ok || !bytes.Equal(gotBytes, []byte{1, 2, 3}) {
		t.Fatal("Bytes did not clone input")
	}
	gotBytes[1] = 88
	gotBytes2, _ := bv.AsBytes()
	if !bytes.Equal(gotBytes2, []byte{1, 2, 3}) {
		t.Fatal("AsBytes did not clone output")
	}
	if _, ok := Null().AsBytes(); ok {
		t.Fatal("Null.AsBytes must fail")
	}

	if txt, ok := Text("hi").AsText(); !ok || txt != "hi" {
		t.Fatal("Text/AsText failed")
	}
	if _, ok := Null().AsText(); ok {
		t.Fatal("Null.AsText must fail")
	}

	lv := List(Int64(1), Null())
	items, ok := lv.AsList()
	if !ok || len(items) != 2 {
		t.Fatal("List/AsList failed")
	}
	items[0] = Bool(false)
	items2, _ := lv.AsList()
	if items2[0].String() != "I1" {
		t.Fatal("AsList did not clone output")
	}
	if _, ok := Null().AsList(); ok {
		t.Fatal("Null.AsList must fail")
	}

	mv, err := NewMap([]Entry{{Key: Text("a"), Value: Bool(true)}})
	if err != nil {
		t.Fatal(err)
	}
	entries, ok := mv.AsMap()
	if !ok || len(entries) != 1 || entries[0].Key.String() != "S61" {
		t.Fatal("NewMap/AsMap failed")
	}
	if _, ok := Null().AsMap(); ok {
		t.Fatal("Null.AsMap must fail")
	}
	if _, err := NewMap([]Entry{
		{Key: F64Bits(0x7ff8000000000000), Value: Null()},
		{Key: F64Bits(0x7ff0000000000001), Value: Bool(true)},
	}); !errors.Is(err, ErrInvalid) {
		t.Fatalf("NewMap must reject duplicate NaN keys, got %v", err)
	}
}

func TestIntNilPanics(t *testing.T) {
	defer func() {
		if recover() == nil {
			t.Fatal("Int(nil) must panic")
		}
	}()
	Int(nil)
}

func TestCanonicalEncodeRoundTripAndSelfCorpusFixture(t *testing.T) {
	rec := Record{
		ID: "sample/1",
		Fields: []Field{
			{Name: "n", Value: Null()},
			{Name: "t", Value: Bool(true)},
			{Name: "f", Value: Bool(false)},
			{Name: "i", Value: Int64(-12)},
			{Name: "d", Value: F64Bits(0x8000000000000000)},
			{Name: "x", Value: Bytes([]byte{0x00, 0xff})},
			{Name: "s", Value: Text("hi")},
			{Name: "l", Value: List(Int64(1), Null())},
			{Name: "m", Value: Map(Entry{Key: Text("a"), Value: Bool(true)})},
		},
	}
	encoded, err := EncodeFile([]Record{rec})
	if err != nil {
		t.Fatal(err)
	}
	parsed, err := ParseFile(encoded)
	if err != nil {
		t.Fatal(err)
	}
	reencoded, err := EncodeFile(parsed)
	if err != nil {
		t.Fatal(err)
	}
	if encoded != reencoded {
		t.Fatalf("round-trip mismatch:\n%s\nvs\n%s", encoded, reencoded)
	}
	if v, ok := parsed[0].Field("s"); !ok || v.String() != "S6869" {
		t.Fatalf("Record.Field failed: %v %v", v, ok)
	}
	if _, ok := parsed[0].Field("missing"); ok {
		t.Fatal("missing field returned ok=true")
	}

	// Also verify the committed 85-case test-bootstrap-v1/cases.tfv fixture
	// parses and re-encodes byte-for-byte identically.
	dir, err := os.Getwd()
	if err != nil {
		t.Fatal(err)
	}
	var fixtureBytes []byte
	for {
		cand := filepath.Join(dir, "code", "specs", "fixtures", "test-bootstrap-v1", "cases.tfv")
		if data, rerr := os.ReadFile(cand); rerr == nil {
			fixtureBytes = data
			break
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			t.Fatal("could not find test-bootstrap-v1/cases.tfv")
		}
		dir = parent
	}
	corpusRecords, err := ParseFile(string(fixtureBytes))
	if err != nil {
		t.Fatalf("cases.tfv failed ParseFile: %v", err)
	}
	if len(corpusRecords) != 85 {
		t.Fatalf("cases.tfv record count = %d, want 85", len(corpusRecords))
	}
	corpusEncoded, err := EncodeFile(corpusRecords)
	if err != nil {
		t.Fatal(err)
	}
	if corpusEncoded != string(fixtureBytes) {
		t.Fatal("EncodeFile(ParseFile(cases.tfv)) did not match cases.tfv byte-for-byte")
	}
}

func TestEncodeRejectsInvalidStructures(t *testing.T) {
	tooBigInt, _ := new(big.Int).SetString("1"+strings.Repeat("0", MaxIntDigits), 10)
	deepList := Null()
	for i := 0; i < MaxDepth+1; i++ {
		deepList = List(deepList)
	}
	deepMap := Null()
	for i := 0; i < MaxDepth+1; i++ {
		deepMap = Map(Entry{Key: Int64(0), Value: deepMap})
	}
	badRecords := []Record{
		{ID: "bad id"},
		{ID: "r", Fields: []Field{{Name: "Bad", Value: Null()}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: Null()}, {Name: "a", Value: Bool(true)}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: Int(tooBigInt)}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: Text("\xff")}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: deepList}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: deepMap}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: Map(Entry{Key: Text("\xff"), Value: Null()})}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: Map(Entry{Key: Null(), Value: Text("\xff")})}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: Map(Entry{Key: Int64(1), Value: Null()}, Entry{Key: Int64(1), Value: Bool(true)})}}},
		{ID: "r", Fields: []Field{{Name: "a", Value: Value{kind: ValueKind(99)}}}},
	}
	for i, r := range badRecords {
		if _, err := EncodeRecord(r); err == nil {
			t.Errorf("case %d: EncodeRecord unexpectedly succeeded", i)
		}
	}
	if _, err := EncodeFile([]Record{{ID: "dup"}, {ID: "dup"}}); !errors.Is(err, ErrInvalid) {
		t.Fatalf("duplicate ID in EncodeFile must fail: %v", err)
	}
	if _, err := EncodeFile([]Record{{ID: "bad id"}}); !errors.Is(err, ErrInvalid) {
		t.Fatalf("bad record in EncodeFile must fail: %v", err)
	}
}

func TestValuesEqualAndCanonicalF64(t *testing.T) {
	if CanonicalF64Bits(0x7ff0_0000_0000_0000) == CanonicalNaNBits {
		t.Fatal("+Inf must not equal canonical NaN")
	}
	if CanonicalF64Bits(0x7ff0_0000_0000_0001) != CanonicalNaNBits {
		t.Fatal("signaling NaN must canonicalise")
	}
	if ValuesEqual(F64Bits(0x8000_0000_0000_0000), F64Bits(0)) {
		t.Fatal("-0.0 must not equal +0.0")
	}
	if !ValuesEqual(F64Bits(0x7ff0_0000_0000_0001), F64Bits(0xfff8_0000_0000_0000)) {
		t.Fatal("different NaN payloads must compare equal")
	}
	if ValuesEqual(Bytes([]byte("a")), Text("a")) {
		t.Fatal("bytes must not equal text")
	}
	if ValuesEqual(Int64(1), F64(1)) {
		t.Fatal("int must not equal f64")
	}
	// Hand-built duplicate-key map must not compare equal to a single-entry map.
	dupMap := Map(Entry{Key: Int64(1), Value: Bool(true)}, Entry{Key: Int64(1), Value: Bool(true)})
	singleMap := Map(Entry{Key: Int64(1), Value: Bool(true)})
	if ValuesEqual(dupMap, singleMap) {
		t.Fatal("different sized maps cannot be equal")
	}
	dupTwo := Map(Entry{Key: Int64(1), Value: Bool(true)}, Entry{Key: Int64(1), Value: Bool(true)})
	distinctTwo := Map(Entry{Key: Int64(1), Value: Bool(true)}, Entry{Key: Int64(2), Value: Bool(true)})
	if ValuesEqual(dupTwo, distinctTwo) {
		t.Fatal("hand-built duplicate key map falsely matched distinct map")
	}
	if ValuesEqual(List(Int64(1)), List(Int64(1), Int64(2))) || ValuesEqual(List(Int64(1)), List(Int64(2))) {
		t.Fatal("unequal lists compared equal")
	}
	if ValuesEqual(Map(Entry{Key: Text("a"), Value: Int64(1)}), Map(Entry{Key: Text("a"), Value: Int64(2)})) {
		t.Fatal("maps with different values compared equal")
	}
	if ValuesEqual(Value{kind: KindInt}, Int64(1)) || !ValuesEqual(Value{kind: KindInt}, Int64(0)) {
		t.Fatal("zero intVal did not compare as 0")
	}
	if ValuesEqual(Value{kind: ValueKind(99)}, Value{kind: ValueKind(99)}) {
		t.Fatal("unknown ValueKind must not compare equal")
	}
	if _, err := EncodeRecord(Record{ID: ""}); !errors.Is(err, ErrInvalid) {
		t.Fatal("empty record ID must fail")
	}
	// ParseError exposes 1-based line numbers.
	_, err := ParseFile("tfv 1\n# comment\nbad! R0\n")
	var pe *ParseError
	if !errors.As(err, &pe) || pe.Line != 3 {
		t.Fatalf("expected ParseError on line 3, got %v", err)
	}
}
