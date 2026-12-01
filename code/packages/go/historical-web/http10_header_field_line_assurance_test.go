package historicalweb_test

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math/rand"
	"reflect"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

const http10HeaderFieldLineProfile = "http-1.0-header-field-line-1996"

type http10HeaderFieldLineFixture struct {
	Format     string                          `json:"format"`
	Profile    string                          `json:"profile"`
	Positive   []http10HeaderFieldLinePositive `json:"positive"`
	Negative   []http10HeaderFieldLineNegative `json:"negative"`
	TypeErrors []json.RawMessage               `json:"type_errors"`
}

type http10HeaderFieldLinePositive struct {
	ID       string `json:"id"`
	WireHex  string `json:"wire_hex"`
	NameHex  string `json:"name_hex"`
	ValueHex string `json:"value_hex"`
}

type http10HeaderFieldLineNegative struct {
	ID      string `json:"id"`
	WireHex string `json:"wire_hex"`
}

type http10HeaderFieldLineOracleResult struct {
	name  string
	value string
	valid bool
}

func loadHTTP10HeaderFieldLineFixture(t *testing.T) http10HeaderFieldLineFixture {
	t.Helper()
	var fixture http10HeaderFieldLineFixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json", &fixture)
	if fixture.Format != "historical-web-http10-header-field-line-v1" || fixture.Profile != http10HeaderFieldLineProfile {
		t.Fatalf("unexpected HWEB29 fixture identity: %q %q", fixture.Format, fixture.Profile)
	}
	if len(fixture.Positive) != 15 || len(fixture.Negative) != 33 || len(fixture.TypeErrors) != 6 {
		t.Fatalf("fixture shape changed: positives=%d negatives=%d type-errors=%d", len(fixture.Positive), len(fixture.Negative), len(fixture.TypeErrors))
	}
	return fixture
}

func decodeHTTP10HeaderFieldHex(t *testing.T, encoded string) []byte {
	t.Helper()
	value, err := hex.DecodeString(encoded)
	if err != nil {
		t.Fatalf("invalid HWEB29 fixture hex %q: %v", encoded, err)
	}
	return value
}

func http10HeaderFieldNameOctetAllowed(octet byte) bool {
	if octet < 0x21 || octet > 0x7e {
		return false
	}
	// RFC 1945 tspecials, enumerated here so this oracle does not call the
	// production token checker or reuse the Python module's helper.
	for _, special := range []byte{'(', ')', '<', '>', '@', ',', ';', ':', '\\', '"', '/', '[', ']', '?', '=', '{', '}'} {
		if octet == special {
			return false
		}
	}
	return true
}

func http10HeaderFieldValueOctetAllowed(octet byte) bool {
	return octet == '\t' || (octet >= 0x20 && octet != 0x7f)
}

// http10HeaderFieldLineGrammarOracle splits on the first colon, checks the
// original bytes, and requires exactly one final CRLF.
func http10HeaderFieldLineGrammarOracle(wire []byte) http10HeaderFieldLineOracleResult {
	if len(wire) < 4 || !bytes.HasSuffix(wire, []byte{'\r', '\n'}) {
		return http10HeaderFieldLineOracleResult{}
	}
	line := wire[:len(wire)-2]
	delimiter := bytes.IndexByte(line, ':')
	if delimiter <= 0 {
		return http10HeaderFieldLineOracleResult{}
	}
	name, value := line[:delimiter], line[delimiter+1:]
	for _, octet := range name {
		if !http10HeaderFieldNameOctetAllowed(octet) {
			return http10HeaderFieldLineOracleResult{}
		}
	}
	for _, octet := range value {
		if !http10HeaderFieldValueOctetAllowed(octet) {
			return http10HeaderFieldLineOracleResult{}
		}
	}
	return http10HeaderFieldLineOracleResult{name: string(name), value: string(value), valid: true}
}

func checkHTTP10HeaderFieldLine(t *testing.T, wire []byte) {
	t.Helper()
	want := http10HeaderFieldLineGrammarOracle(wire)
	got, err := historicalweb.ParseHTTP10HeaderFieldLine(wire)
	if !want.valid {
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10HeaderFieldLine) || !reflect.DeepEqual(got, historicalweb.HTTP10HeaderFieldLine{}) {
			t.Fatalf("invalid line % x returned %#v, %v", wire, got, err)
		}
		return
	}
	if err != nil || got != (historicalweb.HTTP10HeaderFieldLine{Name: want.name, Value: want.value}) {
		t.Fatalf("line % x returned %#v, %v; oracle wants (% x,% x)", wire, got, err, []byte(want.name), []byte(want.value))
	}
}

func TestHTTP10HeaderFieldLineReplaysUnchangedHWEB29Vectors(t *testing.T) {
	fixture := loadHTTP10HeaderFieldLineFixture(t)
	for _, test := range fixture.Positive {
		t.Run("positive/"+test.ID, func(t *testing.T) {
			wire := decodeHTTP10HeaderFieldHex(t, test.WireHex)
			wantName := decodeHTTP10HeaderFieldHex(t, test.NameHex)
			wantValue := decodeHTTP10HeaderFieldHex(t, test.ValueHex)
			got, err := historicalweb.ParseHTTP10HeaderFieldLine(wire)
			if err != nil || got != (historicalweb.HTTP10HeaderFieldLine{Name: string(wantName), Value: string(wantValue)}) {
				t.Fatalf("parse returned %#v, %v", got, err)
			}
			checkHTTP10HeaderFieldLine(t, wire)
		})
	}
	for _, test := range fixture.Negative {
		t.Run("negative/"+test.ID, func(t *testing.T) { checkHTTP10HeaderFieldLine(t, decodeHTTP10HeaderFieldHex(t, test.WireHex)) })
	}
}

func TestHTTP10HeaderFieldLineUsesOnlyTheFirstColon(t *testing.T) {
	for _, test := range []struct {
		wire  string
		name  string
		value string
	}{
		{"A::\r\n", "A", ":"},
		{"A:::B:C\r\n", "A", "::B:C"},
		{"X: \tvalue \t\r\n", "X", " \tvalue \t"},
		{"x-Test:high\xff\x80\r\n", "x-Test", "high\xff\x80"},
	} {
		got, err := historicalweb.ParseHTTP10HeaderFieldLine([]byte(test.wire))
		if err != nil || got != (historicalweb.HTTP10HeaderFieldLine{Name: test.name, Value: test.value}) {
			t.Errorf("% x returned %#v, %v", []byte(test.wire), got, err)
		}
	}
}

func TestHTTP10HeaderFieldLineEverySingleNameAndValueOctet(t *testing.T) {
	checkedNames, acceptedNames := 0, 0
	checkedValues, acceptedValues := 0, 0
	for octet := 0; octet < 256; octet++ {
		nameLine := append([]byte{byte(octet), ':'}, []byte("x\r\n")...)
		checkHTTP10HeaderFieldLine(t, nameLine)
		checkedNames++
		if http10HeaderFieldNameOctetAllowed(byte(octet)) {
			acceptedNames++
		}
		valueLine := append([]byte("A:"), byte(octet), '\r', '\n')
		checkHTTP10HeaderFieldLine(t, valueLine)
		checkedValues++
		if http10HeaderFieldValueOctetAllowed(byte(octet)) {
			acceptedValues++
		}
	}
	if checkedNames != 256 || acceptedNames != 77 || checkedValues != 256 || acceptedValues != 224 {
		t.Fatalf("single-octet domains names=%d/%d values=%d/%d", acceptedNames, checkedNames, acceptedValues, checkedValues)
	}
}

func TestHTTP10HeaderFieldLineExhaustiveNameAndValueBytePairs(t *testing.T) {
	checkedNames, acceptedNames := 0, 0
	checkedValues, acceptedValues := 0, 0
	for first := 0; first < 256; first++ {
		for second := 0; second < 256; second++ {
			namePair := []byte{byte(first), byte(second), ':', 'z', '\r', '\n'}
			checkHTTP10HeaderFieldLine(t, namePair)
			checkedNames++
			if http10HeaderFieldLineGrammarOracle(namePair).valid {
				acceptedNames++
			}
			valuePair := []byte{'A', ':', byte(first), byte(second), '\r', '\n'}
			checkHTTP10HeaderFieldLine(t, valuePair)
			checkedValues++
			if http10HeaderFieldValueOctetAllowed(byte(first)) && http10HeaderFieldValueOctetAllowed(byte(second)) {
				acceptedValues++
			}
		}
	}
	if checkedNames != 256*256 || acceptedNames != 77*77+77 || checkedValues != 256*256 || acceptedValues != 224*224 {
		t.Fatalf("pair domains names=%d/%d values=%d/%d", acceptedNames, checkedNames, acceptedValues, checkedValues)
	}
}

func TestHTTP10HeaderFieldLineCRLFAndShortWidthBoundaries(t *testing.T) {
	base := []byte("A:x\r\n")
	for cut := 0; cut < len(base); cut++ {
		checkHTTP10HeaderFieldLine(t, base[:cut])
	}
	for octet := 0; octet < 256; octet++ {
		candidate := append([]byte(nil), base...)
		candidate[len(candidate)-2] = byte(octet)
		checkHTTP10HeaderFieldLine(t, candidate)
		candidate = append([]byte(nil), base...)
		candidate[len(candidate)-1] = byte(octet)
		checkHTTP10HeaderFieldLine(t, candidate)
		appended := append(append([]byte(nil), base...), byte(octet))
		checkHTTP10HeaderFieldLine(t, appended)
	}
	for _, bad := range [][]byte{
		{}, {':'}, {':', '\r', '\n'}, {'A', '\r', '\n'},
		{'A', ':', '\r', 'B', '\r', '\n'}, {'A', ':', '\n', 'B', '\r', '\n'},
		{'A', ':', 'x', '\r', '\n', '\t', 'y', '\r', '\n'},
	} {
		checkHTTP10HeaderFieldLine(t, bad)
	}
}

func TestHTTP10HeaderFieldLineGeneratedConstructiveAndRawProperties(t *testing.T) {
	rng := rand.New(rand.NewSource(0x485745423335))
	nameAlphabet := make([]byte, 0, 77)
	valueAlphabet := make([]byte, 0, 224)
	for octet := 0; octet < 256; octet++ {
		if http10HeaderFieldNameOctetAllowed(byte(octet)) {
			nameAlphabet = append(nameAlphabet, byte(octet))
		}
		if http10HeaderFieldValueOctetAllowed(byte(octet)) {
			valueAlphabet = append(valueAlphabet, byte(octet))
		}
	}
	for index := 0; index < 512; index++ {
		name := make([]byte, 1+rng.Intn(48))
		for position := range name {
			name[position] = nameAlphabet[rng.Intn(len(nameAlphabet))]
		}
		value := make([]byte, rng.Intn(64))
		for position := range value {
			value[position] = valueAlphabet[rng.Intn(len(valueAlphabet))]
		}
		wire := append(append(append(append([]byte(nil), name...), ':'), value...), '\r', '\n')
		checkHTTP10HeaderFieldLine(t, wire)
	}
	for index := 0; index < 512; index++ {
		wire := make([]byte, rng.Intn(96))
		_, _ = rng.Read(wire)
		checkHTTP10HeaderFieldLine(t, wire)
	}
}

func TestHTTP10HeaderFieldLineReturnsOwnedStringsAndPreservesInput(t *testing.T) {
	wire := []byte("X-Name: \tvalue\x80\xff \r\n")
	original := append([]byte(nil), wire...)
	got, err := historicalweb.ParseHTTP10HeaderFieldLine(wire)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(wire, original) {
		t.Fatal("parser modified caller input")
	}
	for index := range wire {
		wire[index] = 'x'
	}
	if got.Name != "X-Name" || got.Value != " \tvalue\x80\xff " {
		t.Fatalf("returned fields depend on mutated input: %#v", got)
	}
}

func TestHTTP10HeaderFieldLineLongFieldsPreserveBytes(t *testing.T) {
	name := bytes.Repeat([]byte{'N'}, 100_000)
	value := append([]byte{' ', '\t'}, bytes.Repeat([]byte{'v'}, 100_000)...)
	value = append(value, ' ', '\t')
	wire := append(append(append(append([]byte(nil), name...), ':'), value...), '\r', '\n')
	got, err := historicalweb.ParseHTTP10HeaderFieldLine(wire)
	if err != nil || got.Name != string(name) || got.Value != string(value) {
		t.Fatalf("large field parse returned sizes %d/%d, %v", len(got.Name), len(got.Value), err)
	}
}

func FuzzHTTP10HeaderFieldLineRawWire(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("X:\r\n"), []byte("A::\r\n"), []byte("X: \tvalue \t\r\n"),
		[]byte("X:\x80\xff\r\n"), []byte(":value\r\n"), []byte("X:word\r\n\tcontinued\r\n"),
		[]byte("X:A\rB\r\n"), []byte("X:\x00\r\n"),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, wire []byte) {
		if len(wire) > 8192 {
			t.Skip()
		}
		checkHTTP10HeaderFieldLine(t, wire)
	})
}

func FuzzHTTP10HeaderFieldLineSplitParts(f *testing.F) {
	for _, seed := range [][]byte{{0, 'A', 'x'}, {1, 'A', ':'}, {0, ':', 'x'}, {2, 'A', ' ', '\t'}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 8192 {
			t.Skip()
		}
		name, value := []byte{}, []byte{}
		if len(data) > 0 {
			parts := data[1:]
			cut := 0
			if len(parts) > 0 {
				cut = int(data[0]) % (len(parts) + 1)
			}
			name, value = parts[:cut], parts[cut:]
		}
		wire := append(append(append(append([]byte(nil), name...), ':'), value...), '\r', '\n')
		checkHTTP10HeaderFieldLine(t, wire)
	})
}
