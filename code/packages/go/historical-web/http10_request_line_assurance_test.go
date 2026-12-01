package historicalweb_test

import (
	"bytes"
	"encoding/hex"
	"errors"
	"math/rand"
	"reflect"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

const http10RequestLineProfile = "http-1.0-request-line-1996"

type http10RequestLineFixture struct {
	SchemaVersion int                            `json:"schema_version"`
	Profile       string                         `json:"profile"`
	Accepted      []http10RequestLineAccepted    `json:"accepted"`
	InvalidWire   []http10RequestLineInvalidWire `json:"invalid_wire"`
	InvalidMethod []string                       `json:"invalid_methods"`
	InvalidTarget []string                       `json:"invalid_targets"`
}

type http10RequestLineAccepted struct {
	ID      string `json:"id"`
	Method  string `json:"method"`
	Target  string `json:"target"`
	WireHex string `json:"wire_hex"`
}

type http10RequestLineInvalidWire struct {
	ID      string `json:"id"`
	WireHex string `json:"wire_hex"`
}

type http10RequestLineOracleResult struct {
	method string
	target string
	valid  bool
}

func loadHTTP10RequestLineFixture(t *testing.T) http10RequestLineFixture {
	t.Helper()
	var fixture http10RequestLineFixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-http10-request-line-v1/vectors.json", &fixture)
	if fixture.SchemaVersion != 1 || fixture.Profile != http10RequestLineProfile {
		t.Fatalf("unexpected HTTP/1.0 request-line fixture identity: version=%d profile=%q", fixture.SchemaVersion, fixture.Profile)
	}
	if len(fixture.Accepted) != 4 || len(fixture.InvalidWire) != 17 || len(fixture.InvalidMethod) != 8 || len(fixture.InvalidTarget) != 12 {
		t.Fatalf("fixture shape changed: accepted=%d invalid-wire=%d methods=%d targets=%d", len(fixture.Accepted), len(fixture.InvalidWire), len(fixture.InvalidMethod), len(fixture.InvalidTarget))
	}
	return fixture
}

func decodeHTTP10Hex(t *testing.T, value string) []byte {
	t.Helper()
	decoded, err := hex.DecodeString(value)
	if err != nil {
		t.Fatalf("fixture has invalid hex %q: %v", value, err)
	}
	return decoded
}

// http10RequestLineGrammarOracle describes complete lines independently by
// splitting on the literal SP and checking the three fields and final CRLF.
func http10RequestLineGrammarOracle(wire []byte) http10RequestLineOracleResult {
	if len(wire) < len("GET / HTTP/1.0\r\n") || !bytes.HasSuffix(wire, []byte("\r\n")) {
		return http10RequestLineOracleResult{}
	}
	for _, value := range wire[:len(wire)-2] {
		if value == '\r' || value == '\n' {
			return http10RequestLineOracleResult{}
		}
	}
	line := wire[:len(wire)-2]
	fields := bytes.Split(line, []byte{' '})
	if len(fields) != 3 || !http10RequestLineMethodOracle(fields[0]) || !http10RequestLineTargetOracle(fields[1]) || !bytes.Equal(fields[2], []byte("HTTP/1.0")) {
		return http10RequestLineOracleResult{}
	}
	return http10RequestLineOracleResult{method: string(fields[0]), target: string(fields[1]), valid: true}
}

func http10RequestLineMethodOracle(method []byte) bool {
	return bytes.Equal(method, []byte("GET")) || bytes.Equal(method, []byte("HEAD")) || bytes.Equal(method, []byte("POST"))
}

func http10RequestLineTargetOracle(target []byte) bool {
	if len(target) == 0 || target[0] != '/' {
		return false
	}
	for _, value := range target[1:] {
		if (value >= 'A' && value <= 'Z') || (value >= 'a' && value <= 'z') || (value >= '0' && value <= '9') || value == '/' || value == '.' || value == '_' || value == '-' {
			continue
		}
		return false
	}
	return true
}

func checkHTTP10RequestLine(t *testing.T, wire []byte) {
	t.Helper()
	want := http10RequestLineGrammarOracle(wire)
	got, err := historicalweb.ParseHTTP10RequestLine(wire)
	if !want.valid {
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) || !reflect.DeepEqual(got, historicalweb.HTTP10RequestLine{}) {
			t.Fatalf("invalid wire % x returned %#v, %v", wire, got, err)
		}
		return
	}
	if err != nil || got != (historicalweb.HTTP10RequestLine{Method: want.method, Target: want.target}) {
		t.Fatalf("wire % x returned %#v, %v; oracle wants (%q,%q)", wire, got, err, want.method, want.target)
	}
	encoded, err := historicalweb.EncodeHTTP10RequestLine(got.Method, got.Target)
	if err != nil || !bytes.Equal(encoded, wire) {
		t.Fatalf("accepted wire did not round trip: got % x, %v; want % x", encoded, err, wire)
	}
}

func TestHTTP10RequestLineReplaysSharedFixture(t *testing.T) {
	fixture := loadHTTP10RequestLineFixture(t)
	for _, test := range fixture.Accepted {
		t.Run("accepted/"+test.ID, func(t *testing.T) {
			wire := decodeHTTP10Hex(t, test.WireHex)
			want := historicalweb.HTTP10RequestLine{Method: test.Method, Target: test.Target}
			got, err := historicalweb.ParseHTTP10RequestLine(wire)
			if err != nil || got != want {
				t.Fatalf("parse returned %#v, %v; want %#v", got, err, want)
			}
			encoded, err := historicalweb.EncodeHTTP10RequestLine(test.Method, test.Target)
			if err != nil || !bytes.Equal(encoded, wire) {
				t.Fatalf("encode returned % x, %v; want % x", encoded, err, wire)
			}
			checkHTTP10RequestLine(t, wire)
		})
	}
	for _, test := range fixture.InvalidWire {
		t.Run("invalid/"+test.ID, func(t *testing.T) { checkHTTP10RequestLine(t, decodeHTTP10Hex(t, test.WireHex)) })
	}
	for _, method := range fixture.InvalidMethod {
		if wire, err := historicalweb.EncodeHTTP10RequestLine(method, "/ok"); !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) || wire != nil {
			t.Errorf("encoder accepted invalid method %q: % x, %v", method, wire, err)
		}
	}
	for _, target := range fixture.InvalidTarget {
		if wire, err := historicalweb.EncodeHTTP10RequestLine("GET", target); !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) || wire != nil {
			t.Errorf("encoder accepted invalid target %q: % x, %v", target, wire, err)
		}
	}
}

func TestHTTP10RequestLineDoesNotOverlapHWEB00(t *testing.T) {
	var legacy struct {
		HTTP struct {
			Requests []struct {
				WireHex string `json:"wire_hex"`
			} `json:"requests"`
		} `json:"http-0.9"`
	}
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-v1/vectors.json", &legacy)
	if len(legacy.HTTP.Requests) == 0 {
		t.Fatal("HWEB00 fixture has no requests")
	}
	for _, test := range legacy.HTTP.Requests {
		if got, err := historicalweb.ParseHTTP10RequestLine(decodeHTTP10Hex(t, test.WireHex)); !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) || got != (historicalweb.HTTP10RequestLine{}) {
			t.Errorf("HWEB08 parser accepted HWEB00 request: %#v, %v", got, err)
		}
	}
	fixture := loadHTTP10RequestLineFixture(t)
	for _, test := range fixture.Accepted {
		if _, err := historicalweb.ParseHTTP09Request(decodeHTTP10Hex(t, test.WireHex)); err == nil {
			t.Errorf("HWEB00 parser accepted HWEB08 request %q", test.ID)
		}
	}
}

func TestHTTP10RequestLineExhaustiveTargetSuffixOctetPairs(t *testing.T) {
	checked, valid := 0, 0
	for first := 0; first < 256; first++ {
		for second := 0; second < 256; second++ {
			wire := append([]byte("GET /"), byte(first), byte(second))
			wire = append(wire, []byte(" HTTP/1.0\r\n")...)
			checkHTTP10RequestLine(t, wire)
			checked++
			if http10RequestLineTargetOracle([]byte{'/', byte(first), byte(second)}) {
				valid++
			}
		}
	}
	if checked != 256*256 || valid != 66*66 {
		t.Fatalf("target pair matrix checked=%d valid=%d", checked, valid)
	}
}

func TestHTTP10RequestLineExhaustiveMethodBytesAndShortPairs(t *testing.T) {
	checked := 0
	for _, method := range [][]byte{[]byte("GET"), []byte("HEAD"), []byte("POST")} {
		for index := range method {
			for octet := 0; octet < 256; octet++ {
				candidate := append([]byte(nil), method...)
				candidate[index] = byte(octet)
				wire := append(append(append([]byte(nil), candidate...), ' ', '/', ' '), []byte("HTTP/1.0\r\n")...)
				checkHTTP10RequestLine(t, wire)
				checked++
			}
		}
	}
	for first := 0; first < 256; first++ {
		for second := 0; second < 256; second++ {
			wire := append([]byte{byte(first), byte(second), ' ', '/', ' '}, []byte("HTTP/1.0\r\n")...)
			checkHTTP10RequestLine(t, wire)
			checked++
		}
	}
	if checked != (3+4+4)*256+256*256 {
		t.Fatalf("method domain checked %d cases", checked)
	}
}

func TestHTTP10RequestLineExhaustiveVersionSeparatorAndSuffixOctets(t *testing.T) {
	base := []byte("GET / HTTP/1.0\r\n")
	checked := 0
	for index := range []byte("HTTP/1.0") {
		for octet := 0; octet < 256; octet++ {
			candidate := append([]byte(nil), base...)
			candidate[6+index] = byte(octet)
			checkHTTP10RequestLine(t, candidate)
			checked++
		}
	}
	for index := 0; index < len(base); index++ {
		if base[index] != ' ' && index != len(base)-2 && index != len(base)-1 {
			continue
		}
		for octet := 0; octet < 256; octet++ {
			candidate := append([]byte(nil), base...)
			candidate[index] = byte(octet)
			checkHTTP10RequestLine(t, candidate)
			checked++
		}
	}
	if checked != len("HTTP/1.0")*256+4*256 {
		t.Fatalf("framing/version matrix checked %d cases", checked)
	}
}

func TestHTTP10RequestLinePropertyGeneratedRoundTripsAndMalformedBytes(t *testing.T) {
	rng := rand.New(rand.NewSource(0x485745423333))
	methods := []string{"GET", "HEAD", "POST"}
	alphabet := []byte("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789/._-")
	for index := 0; index < 512; index++ {
		method := methods[rng.Intn(len(methods))]
		target := make([]byte, 1+rng.Intn(48))
		target[0] = '/'
		for position := 1; position < len(target); position++ {
			target[position] = alphabet[rng.Intn(len(alphabet))]
		}
		encoded, err := historicalweb.EncodeHTTP10RequestLine(method, string(target))
		if err != nil {
			t.Fatal(err)
		}
		got, err := historicalweb.ParseHTTP10RequestLine(encoded)
		if err != nil || got != (historicalweb.HTTP10RequestLine{Method: method, Target: string(target)}) {
			t.Fatalf("generated request round trip failed: %#v, %v", got, err)
		}
	}
	for index := 0; index < 512; index++ {
		wire := make([]byte, rng.Intn(64))
		_, _ = rng.Read(wire)
		checkHTTP10RequestLine(t, wire)
	}
}

func TestHTTP10RequestLineParserAndEncoderOwnership(t *testing.T) {
	wire := []byte("POST /mutable/path HTTP/1.0\r\n")
	parsed, err := historicalweb.ParseHTTP10RequestLine(wire)
	if err != nil {
		t.Fatal(err)
	}
	for index := range wire {
		wire[index] = 'x'
	}
	if parsed != (historicalweb.HTTP10RequestLine{Method: "POST", Target: "/mutable/path"}) {
		t.Fatalf("parser retained caller bytes: %#v", parsed)
	}
	first, err := historicalweb.EncodeHTTP10RequestLine(parsed.Method, parsed.Target)
	if err != nil {
		t.Fatal(err)
	}
	second, err := historicalweb.EncodeHTTP10RequestLine(parsed.Method, parsed.Target)
	if err != nil {
		t.Fatal(err)
	}
	for index := range first {
		first[index] = 'x'
	}
	if !bytes.Equal(second, []byte("POST /mutable/path HTTP/1.0\r\n")) {
		t.Fatalf("encoder reused result storage: % x", second)
	}
}

func TestHTTP10RequestLineErrorsAreAtomic(t *testing.T) {
	for _, wire := range [][]byte{nil, {}, []byte("GET / HTTP/1.0\n"), []byte("GET / HTTP/1.0\r\nextra"), []byte("abcd  HTTP/1.0\r\n")} {
		got, err := historicalweb.ParseHTTP10RequestLine(wire)
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) || got != (historicalweb.HTTP10RequestLine{}) {
			t.Errorf("invalid input returned partial parse: %#v, %v", got, err)
		}
	}
	for _, pair := range [][2]string{{"get", "/ok"}, {"PUT", "/ok"}, {"GET", "relative"}, {"GET", "/a?b"}} {
		got, err := historicalweb.EncodeHTTP10RequestLine(pair[0], pair[1])
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) || got != nil {
			t.Errorf("invalid fields returned partial wire % x, %v", got, err)
		}
	}
}

func FuzzHTTP10RequestLineRawWire(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("GET / HTTP/1.0\r\n"), []byte("HEAD /robots.txt HTTP/1.0\r\n"),
		[]byte("POST /form/v1_item-2 HTTP/1.0\r\n"), []byte("get / HTTP/1.0\r\n"),
		[]byte("GET / HTTP/1.0\n"), []byte("GET //? HTTP/1.0\r\n"),
		[]byte("GET /\xff HTTP/1.0\r\n"), []byte("GET / HTTP/1.0\r\nextra"),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, wire []byte) {
		if len(wire) > 4096 {
			t.Skip()
		}
		checkHTTP10RequestLine(t, wire)
	})
}

func FuzzHTTP10RequestLineStructuredEncoder(f *testing.F) {
	for _, seed := range [][2]string{{"GET", "/"}, {"HEAD", "/robots.txt"}, {"POST", "/form/v1_item-2"}, {"get", "/"}, {"GET", "/a?b"}} {
		f.Add(seed[0], seed[1])
	}
	f.Fuzz(func(t *testing.T, method, target string) {
		valid := http10RequestLineMethodOracle([]byte(method)) && http10RequestLineTargetOracle([]byte(target))
		wire, err := historicalweb.EncodeHTTP10RequestLine(method, target)
		if !valid {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10RequestLine) || wire != nil {
				t.Fatalf("invalid fields %q %q returned % x, %v", method, target, wire, err)
			}
			return
		}
		if err != nil || !bytes.Equal(wire, []byte(method+" "+target+" HTTP/1.0\r\n")) {
			t.Fatalf("valid fields encoded as % x, %v", wire, err)
		}
		got, err := historicalweb.ParseHTTP10RequestLine(wire)
		if err != nil || got != (historicalweb.HTTP10RequestLine{Method: method, Target: target}) {
			t.Fatalf("encoded fields parsed as %#v, %v", got, err)
		}
	})
}
