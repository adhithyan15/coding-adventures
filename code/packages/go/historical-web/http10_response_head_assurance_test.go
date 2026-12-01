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

const http10ResponseHeadProfile = "http-1.0-response-head-1996"

type http10ResponseHeadFixture struct {
	Format     string                       `json:"format"`
	Profile    string                       `json:"profile"`
	Positive   []http10ResponseHeadPositive `json:"positive"`
	Negative   []http10ResponseHeadNegative `json:"negative"`
	TypeErrors []json.RawMessage            `json:"type_errors"`
}

type http10ResponseHeadPositive struct {
	ID            string                           `json:"id"`
	WireHex       string                           `json:"wire_hex"`
	StatusWireHex string                           `json:"status_wire_hex"`
	StatusCode    int                              `json:"status_code"`
	ReasonHex     string                           `json:"reason_hex"`
	Headers       []http10ResponseHeadFixtureField `json:"headers"`
}

type http10ResponseHeadFixtureField struct {
	NameHex  string `json:"name_hex"`
	ValueHex string `json:"value_hex"`
}

type http10ResponseHeadNegative struct {
	ID      string `json:"id"`
	WireHex string `json:"wire_hex"`
}

type http10ResponseHeadOracleResult struct {
	statusCode int
	reason     string
	headers    []historicalweb.HTTP10HeaderFieldLine
	valid      bool
}

func loadHTTP10ResponseHeadFixture(t *testing.T) http10ResponseHeadFixture {
	t.Helper()
	var fixture http10ResponseHeadFixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-http10-response-head-v1/vectors.json", &fixture)
	if fixture.Format != "historical-web-http10-response-head-v1" || fixture.Profile != http10ResponseHeadProfile {
		t.Fatalf("unexpected HWEB31 fixture identity: %q %q", fixture.Format, fixture.Profile)
	}
	if len(fixture.Positive) != 10 || len(fixture.Negative) != 25 || len(fixture.TypeErrors) != 6 {
		t.Fatalf("fixture shape changed: positives=%d negatives=%d type-errors=%d", len(fixture.Positive), len(fixture.Negative), len(fixture.TypeErrors))
	}
	return fixture
}

func decodeHTTP10ResponseHeadHex(t *testing.T, encoded string) []byte {
	t.Helper()
	value, err := hex.DecodeString(encoded)
	if err != nil {
		t.Fatalf("invalid HWEB31 fixture hex %q: %v", encoded, err)
	}
	return value
}

func http10ResponseHeadValueOctetAllowed(octet byte) bool {
	return octet == '\t' || (octet >= 0x20 && octet != 0x7f)
}

func http10ResponseHeadNameOctetAllowed(octet byte) bool {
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

func http10ResponseHeadStatusModel(line []byte) (int, string, bool) {
	if len(line) < 15 || !bytes.Equal(line[:9], []byte("HTTP/1.0 ")) || !bytes.Equal(line[len(line)-2:], []byte{'\r', '\n'}) {
		return 0, "", false
	}
	status := 0
	for _, octet := range line[9:12] {
		if octet < '0' || octet > '9' {
			return 0, "", false
		}
		status = status*10 + int(octet-'0')
	}
	if status < 100 || status > 599 || line[12] != ' ' {
		return 0, "", false
	}
	reason := line[13 : len(line)-2]
	for _, octet := range reason {
		if !http10ResponseHeadValueOctetAllowed(octet) {
			return 0, "", false
		}
	}
	return status, string(reason), true
}

func http10ResponseHeadFieldModel(line []byte) (historicalweb.HTTP10HeaderFieldLine, bool) {
	delimiter := bytes.IndexByte(line, ':')
	if delimiter <= 0 {
		return historicalweb.HTTP10HeaderFieldLine{}, false
	}
	name, value := line[:delimiter], line[delimiter+1:]
	for _, octet := range name {
		if !http10ResponseHeadNameOctetAllowed(octet) {
			return historicalweb.HTTP10HeaderFieldLine{}, false
		}
	}
	for _, octet := range value {
		if !http10ResponseHeadValueOctetAllowed(octet) {
			return historicalweb.HTTP10HeaderFieldLine{}, false
		}
	}
	return historicalweb.HTTP10HeaderFieldLine{Name: string(name), Value: string(value)}, true
}

func http10ResponseHeadBlockModel(block []byte) ([]historicalweb.HTTP10HeaderFieldLine, bool) {
	if len(block) == 0 {
		return nil, false
	}
	fields := make([]historicalweb.HTTP10HeaderFieldLine, 0)
	cursor := 0
	for cursor < len(block) {
		relative := bytes.Index(block[cursor:], []byte{'\r', '\n'})
		if relative < 0 {
			return nil, false
		}
		lineEnd := cursor + relative
		next := lineEnd + 2
		if lineEnd == cursor {
			return fields, next == len(block)
		}
		field, valid := http10ResponseHeadFieldModel(block[cursor : next-2])
		if !valid {
			return nil, false
		}
		fields = append(fields, field)
		cursor = next
	}
	return nil, false
}

// http10ResponseHeadGrammarOracle models the boundary composition directly:
// the first CRLF ends the status row and the remaining bytes are the block.
func http10ResponseHeadGrammarOracle(wire []byte) http10ResponseHeadOracleResult {
	statusEnd := bytes.Index(wire, []byte{'\r', '\n'})
	if statusEnd < 0 {
		return http10ResponseHeadOracleResult{}
	}
	statusLineEnd := statusEnd + 2
	status, reason, valid := http10ResponseHeadStatusModel(wire[:statusLineEnd])
	if !valid {
		return http10ResponseHeadOracleResult{}
	}
	headers, valid := http10ResponseHeadBlockModel(wire[statusLineEnd:])
	if !valid {
		return http10ResponseHeadOracleResult{}
	}
	return http10ResponseHeadOracleResult{statusCode: status, reason: reason, headers: headers, valid: true}
}

func checkHTTP10ResponseHead(t *testing.T, wire []byte) {
	t.Helper()
	want := http10ResponseHeadGrammarOracle(wire)
	got, err := historicalweb.ParseHTTP10ResponseHead(wire)
	if !want.valid {
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10ResponseHead) || !reflect.DeepEqual(got, historicalweb.HTTP10ResponseHead{}) {
			t.Fatalf("invalid head % x returned %#v, %v; want zero and sentinel", wire, got, err)
		}
		return
	}
	if err != nil || got.StatusLine != (historicalweb.HTTP10StatusLine{StatusCode: want.statusCode, Reason: want.reason}) || !reflect.DeepEqual(got.Headers, want.headers) {
		t.Fatalf("head % x returned %#v, %v; oracle wants (%d,% x,%#v)", wire, got, err, want.statusCode, []byte(want.reason), want.headers)
	}
	if len(want.headers) == 0 && got.Headers == nil {
		t.Fatalf("valid empty-header response returned nil headers")
	}
}

func TestHTTP10ResponseHeadReplaysUnchangedHWEB31Vectors(t *testing.T) {
	fixture := loadHTTP10ResponseHeadFixture(t)
	for _, test := range fixture.Positive {
		t.Run("positive/"+test.ID, func(t *testing.T) {
			wire := decodeHTTP10ResponseHeadHex(t, test.WireHex)
			statusWire := decodeHTTP10ResponseHeadHex(t, test.StatusWireHex)
			reason := decodeHTTP10ResponseHeadHex(t, test.ReasonHex)
			statusCode, modeledReason, statusValid := http10ResponseHeadStatusModel(statusWire)
			if !bytes.HasPrefix(wire, statusWire) || !statusValid || statusCode != test.StatusCode || !bytes.Equal([]byte(modeledReason), reason) {
				t.Fatalf("fixture status seam differs for %q", test.ID)
			}
			want := historicalweb.HTTP10ResponseHead{
				StatusLine: historicalweb.HTTP10StatusLine{StatusCode: test.StatusCode, Reason: string(reason)},
				Headers:    make([]historicalweb.HTTP10HeaderFieldLine, len(test.Headers)),
			}
			for index, field := range test.Headers {
				want.Headers[index] = historicalweb.HTTP10HeaderFieldLine{
					Name:  string(decodeHTTP10ResponseHeadHex(t, field.NameHex)),
					Value: string(decodeHTTP10ResponseHeadHex(t, field.ValueHex)),
				}
			}
			got, err := historicalweb.ParseHTTP10ResponseHead(wire)
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("parse returned %#v, %v; want %#v", got, err, want)
			}
			checkHTTP10ResponseHead(t, wire)
		})
	}
	for _, test := range fixture.Negative {
		t.Run("negative/"+test.ID, func(t *testing.T) { checkHTTP10ResponseHead(t, decodeHTTP10ResponseHeadHex(t, test.WireHex)) })
	}
}

func TestHTTP10ResponseHeadAllStatusCodesAndHeaderBlockCompositions(t *testing.T) {
	blocks := [][]byte{
		[]byte("\r\n"), []byte("X:a\r\n\r\n"), []byte("X:a\r\n"),
		[]byte("\r\nx"), []byte("X:a\r\n\r\nZ:b\r\n"),
	}
	checked, accepted := 0, 0
	for code := 0; code < 1000; code++ {
		status := []byte(fmt.Sprintf("HTTP/1.0 %03d x\r\n", code))
		for _, block := range blocks {
			wire := append(append([]byte(nil), status...), block...)
			checkHTTP10ResponseHead(t, wire)
			checked++
			if code >= 100 && code <= 599 && (bytes.Equal(block, []byte("\r\n")) || bytes.Equal(block, []byte("X:a\r\n\r\n"))) {
				accepted++
			}
		}
	}
	if checked != 1000*len(blocks) || accepted != 1000 {
		t.Fatalf("status/block product checked=%d accepted=%d", checked, accepted)
	}
}

func TestHTTP10ResponseHeadFirstAndLastCRLFSeams(t *testing.T) {
	status := []byte("HTTP/1.0 200 OK\r\n")
	block := []byte("X:v\r\n\r\n")
	statusCRLF, blockCRLF := 0, 0
	for octet := 0; octet < 256; octet++ {
		for position := 0; position < 2; position++ {
			ending := []byte{'\r', '\n'}
			ending[position] = byte(octet)
			candidate := append(append([]byte(nil), status[:len(status)-2]...), ending...)
			candidate = append(candidate, block...)
			checkHTTP10ResponseHead(t, candidate)
			statusCRLF++

			ending = []byte{'\r', '\n'}
			ending[position] = byte(octet)
			candidate = append(append([]byte(nil), status...), []byte("X:v\r\n")...)
			candidate = append(candidate, ending...)
			checkHTTP10ResponseHead(t, candidate)
			blockCRLF++
		}
		checkHTTP10ResponseHead(t, append(append([]byte(nil), status...), append([]byte("\r\n"), byte(octet))...))
	}
	if statusCRLF != 512 || blockCRLF != 512 {
		t.Fatalf("CRLF seam checks status=%d block=%d", statusCRLF, blockCRLF)
	}
	for cut := 0; cut < len(status); cut++ {
		checkHTTP10ResponseHead(t, append(append([]byte(nil), status[:cut]...), block...))
	}
}

func TestHTTP10ResponseHeadConstructiveAndMalformedProperties(t *testing.T) {
	rng := rand.New(rand.NewSource(0x485745423337))
	valueAlphabet := make([]byte, 0, 224)
	nameAlphabet := []byte("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&'*+-.^_`|~")
	for octet := 0; octet < 256; octet++ {
		if http10ResponseHeadValueOctetAllowed(byte(octet)) {
			valueAlphabet = append(valueAlphabet, byte(octet))
		}
	}
	for index := 0; index < 512; index++ {
		code := 100 + rng.Intn(500)
		reason := make([]byte, rng.Intn(24))
		for position := range reason {
			reason[position] = valueAlphabet[rng.Intn(len(valueAlphabet))]
		}
		wire := []byte(fmt.Sprintf("HTTP/1.0 %03d ", code))
		wire = append(wire, reason...)
		wire = append(wire, '\r', '\n')
		for rows := rng.Intn(8); rows > 0; rows-- {
			name := []byte{nameAlphabet[rng.Intn(len(nameAlphabet))]}
			value := make([]byte, rng.Intn(16))
			for position := range value {
				value[position] = valueAlphabet[rng.Intn(len(valueAlphabet))]
			}
			wire = append(append(append(append(wire, name...), ':'), value...), '\r', '\n')
		}
		wire = append(wire, '\r', '\n')
		checkHTTP10ResponseHead(t, wire)
	}
	for index := 0; index < 512; index++ {
		wire := make([]byte, rng.Intn(128))
		_, _ = rng.Read(wire)
		checkHTTP10ResponseHead(t, wire)
	}
}

func TestHTTP10ResponseHeadInputAndFieldOwnership(t *testing.T) {
	wire := []byte("HTTP/1.0 299 \x80\xff\r\nX-Name: \tvalue\xff\r\nX-Name:two\r\n\r\n")
	original := append([]byte(nil), wire...)
	got, err := historicalweb.ParseHTTP10ResponseHead(wire)
	if err != nil || !bytes.Equal(wire, original) {
		t.Fatalf("parse error=%v input changed=%t", err, !bytes.Equal(wire, original))
	}
	for index := range wire {
		wire[index] = 'x'
	}
	want := historicalweb.HTTP10ResponseHead{
		StatusLine: historicalweb.HTTP10StatusLine{StatusCode: 299, Reason: "\x80\xff"},
		Headers: []historicalweb.HTTP10HeaderFieldLine{
			{Name: "X-Name", Value: " \tvalue\xff"},
			{Name: "X-Name", Value: "two"},
		},
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("returned head aliases caller input: %#v", got)
	}
}

func TestHTTP10ResponseHeadLongReasonAndOrderedRepeatedFields(t *testing.T) {
	reason := bytes.Repeat([]byte{'r'}, 1<<16)
	wire := append([]byte("HTTP/1.0 200 "), reason...)
	wire = append(wire, '\r', '\n')
	for index := 0; index < 10_000; index++ {
		wire = append(wire, []byte(fmt.Sprintf("X:v%d\r\n", index))...)
	}
	wire = append(wire, '\r', '\n')
	got, err := historicalweb.ParseHTTP10ResponseHead(wire)
	if err != nil || got.StatusLine.Reason != string(reason) || len(got.Headers) != 10_000 {
		t.Fatalf("long response returned reason=%d headers=%d err=%v", len(got.StatusLine.Reason), len(got.Headers), err)
	}
	if got.Headers[0] != (historicalweb.HTTP10HeaderFieldLine{Name: "X", Value: "v0"}) || got.Headers[len(got.Headers)-1] != (historicalweb.HTTP10HeaderFieldLine{Name: "X", Value: "v9999"}) {
		t.Fatalf("long response lost duplicate ordering: %#v %#v", got.Headers[0], got.Headers[len(got.Headers)-1])
	}
}

func TestHTTP10ResponseHeadFailuresAreAtomic(t *testing.T) {
	for _, bad := range [][]byte{
		nil, {}, []byte("HTTP/1.0 200 OK\r\n"),
		[]byte("HTTP/1.0 200 OK\r\nX:x\r\n"),
		[]byte("HTTP/1.0 200 OK\r\nX:x\r\n\r\nbody"),
		[]byte("HTTP/1.0 200 OK\r\n\r\nHTTP/1.0 200 OK\r\n\r\n"),
		[]byte("HTTP/1.0 200 OK\r\nX:x\r\nY:\x00\r\n\r\n"),
	} {
		got, err := historicalweb.ParseHTTP10ResponseHead(bad)
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10ResponseHead) || !reflect.DeepEqual(got, historicalweb.HTTP10ResponseHead{}) {
			t.Errorf("invalid response returned partial %#v, %v", got, err)
		}
	}
}

func FuzzHTTP10ResponseHeadRawWire(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("HTTP/1.0 200 OK\r\n\r\n"),
		[]byte("HTTP/1.0 204 \r\nX:\r\n\r\n"),
		[]byte("HTTP/1.0 599 \x80\xff\r\nX:two\r\nX:three\r\n\r\n"),
		[]byte("HTTP/1.0 099 bad\r\n\r\n"),
		[]byte("HTTP/1.0 200 OK\r\nX:x\r\n\r\nbody"),
		[]byte("HTTP/1.0 200 OK\r\nX:x\r\n\tcontinued\r\n\r\n"),
		[]byte("HTTP/1.0 200 OK\r\n\r\nHTTP/1.0 200 OK\r\n\r\n"),
		[]byte("HTTP/1.0 200 OK\n\r\n"),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, wire []byte) {
		if len(wire) > 8192 {
			t.Skip()
		}
		checkHTTP10ResponseHead(t, wire)
	})
}

func FuzzHTTP10ResponseHeadComposedParts(f *testing.F) {
	for _, seed := range []struct {
		code   uint16
		reason []byte
		rows   []byte
	}{
		{200, []byte("OK"), nil}, {204, nil, []byte("X:\r\n")},
		{599, []byte{0x80, 0xff}, []byte("X:two\r\nX:three\r\n")},
		{99, []byte("bad"), nil}, {200, []byte{0}, nil},
	} {
		f.Add(seed.code, seed.reason, seed.rows)
	}
	f.Fuzz(func(t *testing.T, rawCode uint16, reason, rows []byte) {
		if len(reason) > 2048 || len(rows) > 4096 {
			t.Skip()
		}
		code := int(rawCode % 1000)
		wire := []byte(fmt.Sprintf("HTTP/1.0 %03d ", code))
		wire = append(wire, reason...)
		wire = append(wire, '\r', '\n')
		wire = append(wire, rows...)
		wire = append(wire, '\r', '\n')
		checkHTTP10ResponseHead(t, wire)
	})
}
