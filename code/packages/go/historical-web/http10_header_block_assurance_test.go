package historicalweb_test

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"math/rand"
	"reflect"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

const http10HeaderBlockProfile = "http-1.0-header-block-1996"

type http10HeaderBlockFixture struct {
	Format     string                      `json:"format"`
	Profile    string                      `json:"profile"`
	Positive   []http10HeaderBlockPositive `json:"positive"`
	Negative   []http10HeaderBlockNegative `json:"negative"`
	TypeErrors []json.RawMessage           `json:"type_errors"`
}

type http10HeaderBlockPositive struct {
	ID      string                          `json:"id"`
	WireHex string                          `json:"wire_hex"`
	Fields  []http10HeaderBlockFixtureField `json:"fields"`
}

type http10HeaderBlockFixtureField struct {
	NameHex  string `json:"name_hex"`
	ValueHex string `json:"value_hex"`
}

type http10HeaderBlockNegative struct {
	ID      string `json:"id"`
	WireHex string `json:"wire_hex"`
}

type http10HeaderBlockOracleResult struct {
	fields []historicalweb.HTTP10HeaderFieldLine
	valid  bool
}

func loadHTTP10HeaderBlockFixture(t *testing.T) http10HeaderBlockFixture {
	t.Helper()
	var fixture http10HeaderBlockFixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-http10-header-block-v1/vectors.json", &fixture)
	if fixture.Format != "historical-web-http10-header-block-v1" || fixture.Profile != http10HeaderBlockProfile {
		t.Fatalf("unexpected HWEB30 fixture identity: %q %q", fixture.Format, fixture.Profile)
	}
	if len(fixture.Positive) != 12 || len(fixture.Negative) != 24 || len(fixture.TypeErrors) != 6 {
		t.Fatalf("fixture shape changed: positives=%d negatives=%d type-errors=%d", len(fixture.Positive), len(fixture.Negative), len(fixture.TypeErrors))
	}
	return fixture
}

func decodeHTTP10HeaderBlockHex(t *testing.T, encoded string) []byte {
	t.Helper()
	value, err := hex.DecodeString(encoded)
	if err != nil {
		t.Fatalf("invalid HWEB30 fixture hex %q: %v", encoded, err)
	}
	return value
}

func http10HeaderBlockNameOctetAllowed(octet byte) bool {
	if octet < 0x21 || octet > 0x7e {
		return false
	}
	for _, special := range []byte{'(', ')', '<', '>', '@', ',', ';', ':', '\\', '"', '/', '[', ']', '?', '=', '{', '}'} {
		if octet == special {
			return false
		}
	}
	return true
}

func http10HeaderBlockValueOctetAllowed(octet byte) bool {
	return octet == '\t' || (octet >= 0x20 && octet != 0x7f)
}

func http10HeaderBlockFieldModel(line []byte) (historicalweb.HTTP10HeaderFieldLine, bool) {
	delimiter := bytes.IndexByte(line, ':')
	if delimiter <= 0 {
		return historicalweb.HTTP10HeaderFieldLine{}, false
	}
	name, value := line[:delimiter], line[delimiter+1:]
	for _, octet := range name {
		if !http10HeaderBlockNameOctetAllowed(octet) {
			return historicalweb.HTTP10HeaderFieldLine{}, false
		}
	}
	for _, octet := range value {
		if !http10HeaderBlockValueOctetAllowed(octet) {
			return historicalweb.HTTP10HeaderFieldLine{}, false
		}
	}
	return historicalweb.HTTP10HeaderFieldLine{Name: string(name), Value: string(value)}, true
}

// http10HeaderBlockGrammarOracle scans complete CRLF-delimited rows itself;
// it neither calls the HWEB35 parser nor the HWEB36 parser under test.
func http10HeaderBlockGrammarOracle(wire []byte) http10HeaderBlockOracleResult {
	if len(wire) == 0 {
		return http10HeaderBlockOracleResult{}
	}
	fields := make([]historicalweb.HTTP10HeaderFieldLine, 0)
	cursor := 0
	for cursor < len(wire) {
		relative := bytes.Index(wire[cursor:], []byte{'\r', '\n'})
		if relative < 0 {
			return http10HeaderBlockOracleResult{}
		}
		lineEnd := cursor + relative
		next := lineEnd + 2
		if lineEnd == cursor {
			if next != len(wire) {
				return http10HeaderBlockOracleResult{}
			}
			return http10HeaderBlockOracleResult{fields: fields, valid: true}
		}
		field, valid := http10HeaderBlockFieldModel(wire[cursor : next-2])
		if !valid {
			return http10HeaderBlockOracleResult{}
		}
		fields = append(fields, field)
		cursor = next
	}
	return http10HeaderBlockOracleResult{}
}

func checkHTTP10HeaderBlock(t *testing.T, wire []byte) {
	t.Helper()
	want := http10HeaderBlockGrammarOracle(wire)
	got, err := historicalweb.ParseHTTP10HeaderBlock(wire)
	if !want.valid {
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderBlock) || got != nil {
			t.Fatalf("invalid block % x returned %#v, %v; want nil and sentinel", wire, got, err)
		}
		return
	}
	if err != nil || !reflect.DeepEqual(got, want.fields) {
		t.Fatalf("block % x returned %#v, %v; oracle wants %#v", wire, got, err, want.fields)
	}
	if len(want.fields) == 0 && got == nil {
		t.Fatalf("empty block % x returned nil slice", wire)
	}
}

func TestHTTP10HeaderBlockReplaysUnchangedHWEB30Vectors(t *testing.T) {
	fixture := loadHTTP10HeaderBlockFixture(t)
	for _, test := range fixture.Positive {
		t.Run("positive/"+test.ID, func(t *testing.T) {
			wire := decodeHTTP10HeaderBlockHex(t, test.WireHex)
			want := make([]historicalweb.HTTP10HeaderFieldLine, len(test.Fields))
			for index, field := range test.Fields {
				want[index] = historicalweb.HTTP10HeaderFieldLine{
					Name:  string(decodeHTTP10HeaderBlockHex(t, field.NameHex)),
					Value: string(decodeHTTP10HeaderBlockHex(t, field.ValueHex)),
				}
			}
			got, err := historicalweb.ParseHTTP10HeaderBlock(wire)
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("parse returned %#v, %v; want %#v", got, err, want)
			}
			checkHTTP10HeaderBlock(t, wire)
		})
	}
	for _, test := range fixture.Negative {
		t.Run("negative/"+test.ID, func(t *testing.T) { checkHTTP10HeaderBlock(t, decodeHTTP10HeaderBlockHex(t, test.WireHex)) })
	}
}

func TestHTTP10HeaderBlockEmptyResultAndAtomicLateErrors(t *testing.T) {
	fields, err := historicalweb.ParseHTTP10HeaderBlock([]byte("\r\n"))
	if err != nil || fields == nil || len(fields) != 0 {
		t.Fatalf("empty block returned %#v, %v; want nonnil empty slice", fields, err)
	}
	for _, bad := range [][]byte{
		nil, {}, []byte("A:x\r\n"), []byte("A:x\r\nB:y"),
		[]byte("A:x\r\nmalformed\r\n\r\n"), []byte("A:x\r\nB:\x00\r\n\r\n"),
		[]byte("A:x\r\n\r\ntrailer"),
	} {
		got, err := historicalweb.ParseHTTP10HeaderBlock(bad)
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderBlock) || got != nil {
			t.Errorf("bad block % x returned %#v, %v; want nil and sentinel", bad, got, err)
		}
	}
}

func TestHTTP10HeaderBlockFirstBlankLineTerminatesExactly(t *testing.T) {
	for _, test := range []struct {
		wire  string
		valid bool
	}{
		{"\r\n", true},
		{"A:x\r\n\r\n", true},
		{"A:x\r\n\r\n\r\n", false},
		{"\r\nA:x\r\n", false},
		{"A:x\r\n \r\n", false},
		{"A:x\r\n\t\r\n\r\n", false},
		{"A:x\r\n\r\nbody", false},
	} {
		got, err := historicalweb.ParseHTTP10HeaderBlock([]byte(test.wire))
		if test.valid {
			if err != nil || got == nil {
				t.Errorf("valid block %q returned %#v, %v", test.wire, got, err)
			}
		} else if got != nil || !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderBlock) {
			t.Errorf("invalid block %q returned %#v, %v", test.wire, got, err)
		}
	}
}

func TestHTTP10HeaderBlockExhaustiveShortRowHistories(t *testing.T) {
	rows := [][]byte{
		[]byte("A:x\r\n"), []byte("A:y\r\n"), []byte("a:X\r\n"), []byte("X:\r\n"),
		[]byte("\r\n"), []byte("bad\r\n"), []byte("\t\r\n"), []byte("A:\x00\r\n"),
	}
	checked := 0
	for length := 0; length <= 5; length++ {
		count := 1
		for index := 0; index < length; index++ {
			count *= len(rows)
		}
		for packed := 0; packed < count; packed++ {
			value := packed
			var wire []byte
			for index := 0; index < length; index++ {
				wire = append(wire, rows[value%len(rows)]...)
				value /= len(rows)
			}
			wire = append(wire, '\r', '\n')
			checkHTTP10HeaderBlock(t, wire)
			checked++
		}
	}
	want := 0
	for length := 0; length <= 5; length++ {
		count := 1
		for index := 0; index < length; index++ {
			count *= len(rows)
		}
		want += count
	}
	if checked != want {
		t.Fatalf("checked %d row histories, want %d", checked, want)
	}
}

func TestHTTP10HeaderBlockEveryValueAndTerminatorOctet(t *testing.T) {
	checkedValues, checkedTerminators, checkedPairs := 0, 0, 0
	for octet := 0; octet < 256; octet++ {
		checkHTTP10HeaderBlock(t, append([]byte("X:"), byte(octet), '\r', '\n', '\r', '\n'))
		checkedValues++
		for position := 0; position < 2; position++ {
			ending := []byte{'\r', '\n'}
			ending[position] = byte(octet)
			checkHTTP10HeaderBlock(t, append([]byte("X:v\r\n"), ending...))
			checkedTerminators++
		}
		checkHTTP10HeaderBlock(t, append([]byte{'\r', '\n'}, byte(octet)))
	}
	for first := 0; first < 256; first++ {
		for second := 0; second < 256; second++ {
			checkHTTP10HeaderBlock(t, []byte{byte(first), byte(second)})
			checkedPairs++
		}
	}
	if checkedValues != 256 || checkedTerminators != 512 || checkedPairs != 65536 {
		t.Fatalf("octet/terminator domains values=%d endings=%d pairs=%d", checkedValues, checkedTerminators, checkedPairs)
	}
}

func TestHTTP10HeaderBlockConstructiveAndRawProperties(t *testing.T) {
	rng := rand.New(rand.NewSource(0x485745423336))
	nameAlphabet := []byte("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&'*+-.^_`|~")
	valueAlphabet := make([]byte, 0, 224)
	for octet := 0; octet < 256; octet++ {
		if http10HeaderBlockValueOctetAllowed(byte(octet)) {
			valueAlphabet = append(valueAlphabet, byte(octet))
		}
	}
	for index := 0; index < 512; index++ {
		count := rng.Intn(12)
		var wire []byte
		for row := 0; row < count; row++ {
			name := make([]byte, 1+rng.Intn(16))
			for position := range name {
				name[position] = nameAlphabet[rng.Intn(len(nameAlphabet))]
			}
			value := make([]byte, rng.Intn(24))
			for position := range value {
				value[position] = valueAlphabet[rng.Intn(len(valueAlphabet))]
			}
			wire = append(append(append(append(wire, name...), ':'), value...), '\r', '\n')
		}
		wire = append(wire, '\r', '\n')
		checkHTTP10HeaderBlock(t, wire)
	}
	for index := 0; index < 512; index++ {
		wire := make([]byte, rng.Intn(128))
		_, _ = rng.Read(wire)
		checkHTTP10HeaderBlock(t, wire)
	}
}

func TestHTTP10HeaderBlockReturnsDetachedFieldStrings(t *testing.T) {
	wire := []byte("X-First: \tvalue\x80\xff\r\nX-Second:two\r\n\r\n")
	original := append([]byte(nil), wire...)
	fields, err := historicalweb.ParseHTTP10HeaderBlock(wire)
	if err != nil || !bytes.Equal(wire, original) {
		t.Fatalf("parse err=%v input changed=%t", err, !bytes.Equal(wire, original))
	}
	for index := range wire {
		wire[index] = 'x'
	}
	want := []historicalweb.HTTP10HeaderFieldLine{{Name: "X-First", Value: " \tvalue\x80\xff"}, {Name: "X-Second", Value: "two"}}
	if !reflect.DeepEqual(fields, want) {
		t.Fatalf("returned fields alias input: %#v", fields)
	}
}

func TestHTTP10HeaderBlockLargeOrderedRepeatedFieldStress(t *testing.T) {
	const count = 20_000
	var wire bytes.Buffer
	for index := 0; index < count; index++ {
		fmt.Fprintf(&wire, "X:v%d\r\n", index)
	}
	wire.WriteString("\r\n")
	fields, err := historicalweb.ParseHTTP10HeaderBlock(wire.Bytes())
	if err != nil || len(fields) != count {
		t.Fatalf("large block returned %d fields, %v", len(fields), err)
	}
	if fields[0] != (historicalweb.HTTP10HeaderFieldLine{Name: "X", Value: "v0"}) || fields[count-1] != (historicalweb.HTTP10HeaderFieldLine{Name: "X", Value: "v19999"}) {
		t.Fatalf("large block lost order/endpoints: %#v %#v", fields[0], fields[count-1])
	}
}

func FuzzHTTP10HeaderBlockRawWire(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("\r\n"), []byte("A:x\r\n\r\n"), []byte("A:x\r\nB:y\r\n\r\n"),
		[]byte("A:x\r\n\r\nbody"), []byte("A:x\r\n\tcontinued\r\n\r\n"),
		[]byte("A:\x80\xff\r\n\r\n"), []byte("\r\nA:x\r\n"), []byte("A:x\r\n"),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, wire []byte) {
		if len(wire) > 8192 {
			t.Skip()
		}
		checkHTTP10HeaderBlock(t, wire)
	})
}

func FuzzHTTP10HeaderBlockRowHistories(f *testing.F) {
	for _, seed := range [][]byte{nil, {0}, {0, 1}, {4}, {0, 0, 0}, {1, 4, 0}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			t.Skip()
		}
		rows := [][]byte{[]byte("A:x\r\n"), []byte("A:y\r\n"), []byte("\r\n"), []byte("bad\r\n"), []byte("\t\r\n")}
		var wire []byte
		for _, selector := range data {
			wire = append(wire, rows[int(selector)%len(rows)]...)
		}
		wire = append(wire, '\r', '\n')
		checkHTTP10HeaderBlock(t, wire)
	})
}
