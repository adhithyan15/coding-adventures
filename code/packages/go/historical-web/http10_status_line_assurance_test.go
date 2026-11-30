package historicalweb_test

import (
	"bytes"
	"encoding/hex"
	"errors"
	"fmt"
	"math/rand"
	"reflect"
	"testing"

	historicalweb "github.com/adhithyan15/coding-adventures/code/packages/go/historical-web"
)

const http10StatusLineProfile = "http-1.0-status-line-1996"

type http10StatusLineFixture struct {
	SchemaVersion    int                        `json:"schema_version"`
	Profile          string                     `json:"profile"`
	Accepted         []http10StatusLineAccepted `json:"accepted"`
	InvalidWire      []http10StatusLineInvalid  `json:"invalid_wire"`
	InvalidStatus    []int                      `json:"invalid_status_codes"`
	InvalidReasonHex []string                   `json:"invalid_reason_hex"`
}

type http10StatusLineAccepted struct {
	ID         string `json:"id"`
	StatusCode int    `json:"status_code"`
	ReasonHex  string `json:"reason_hex"`
	WireHex    string `json:"wire_hex"`
}

type http10StatusLineInvalid struct {
	ID      string `json:"id"`
	WireHex string `json:"wire_hex"`
}

type http10StatusLineOracleResult struct {
	statusCode int
	reason     string
	valid      bool
}

func loadHTTP10StatusLineFixture(t *testing.T) http10StatusLineFixture {
	t.Helper()
	var fixture http10StatusLineFixture
	readFixtureJSON(t, "../../../specs/fixtures/historical-web-http10-status-line-v1/vectors.json", &fixture)
	if fixture.SchemaVersion != 1 || fixture.Profile != http10StatusLineProfile {
		t.Fatalf("unexpected status-line fixture identity: version=%d profile=%q", fixture.SchemaVersion, fixture.Profile)
	}
	if len(fixture.Accepted) != 14 || len(fixture.InvalidWire) != 22 || len(fixture.InvalidStatus) != 6 || len(fixture.InvalidReasonHex) != 7 {
		t.Fatalf("fixture shape changed: accepted=%d invalid-wire=%d statuses=%d reasons=%d", len(fixture.Accepted), len(fixture.InvalidWire), len(fixture.InvalidStatus), len(fixture.InvalidReasonHex))
	}
	return fixture
}

func decodeHTTP10StatusHex(t *testing.T, encoded string) []byte {
	t.Helper()
	value, err := hex.DecodeString(encoded)
	if err != nil {
		t.Fatalf("invalid fixture hex %q: %v", encoded, err)
	}
	return value
}

// http10StatusLineGrammarOracle uses direct offsets and octet predicates. It
// intentionally does not call the production parser, encoder, or validators.
func http10StatusLineGrammarOracle(wire []byte) http10StatusLineOracleResult {
	if len(wire) < len("HTTP/1.0 000 \r\n") || !bytes.Equal(wire[:min(len(wire), 9)], []byte("HTTP/1.0 ")) || !bytes.HasSuffix(wire, []byte{'\r', '\n'}) {
		return http10StatusLineOracleResult{}
	}
	digits := wire[9:12]
	code := 0
	for _, digit := range digits {
		if digit < '0' || digit > '9' {
			return http10StatusLineOracleResult{}
		}
		code = code*10 + int(digit-'0')
	}
	if code < 100 || code > 599 || wire[12] != ' ' {
		return http10StatusLineOracleResult{}
	}
	reason := wire[13 : len(wire)-2]
	for _, octet := range reason {
		if octet != '\t' && (octet < 0x20 || octet == 0x7f) {
			return http10StatusLineOracleResult{}
		}
	}
	return http10StatusLineOracleResult{statusCode: code, reason: string(reason), valid: true}
}

func checkHTTP10StatusWire(t *testing.T, wire []byte) {
	t.Helper()
	want := http10StatusLineGrammarOracle(wire)
	got, err := historicalweb.ParseHTTP10StatusLine(wire)
	if !want.valid {
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) || got != (historicalweb.HTTP10StatusLine{}) {
			t.Fatalf("invalid wire % x returned %#v, %v", wire, got, err)
		}
		return
	}
	if err != nil || got != (historicalweb.HTTP10StatusLine{StatusCode: want.statusCode, Reason: want.reason}) {
		t.Fatalf("wire % x returned %#v, %v; oracle wants (%d,% x)", wire, got, err, want.statusCode, []byte(want.reason))
	}
	encoded, err := historicalweb.EncodeHTTP10StatusLine(got.StatusCode, got.Reason)
	if err != nil || !bytes.Equal(encoded, wire) {
		t.Fatalf("accepted line did not round trip: % x, %v; want % x", encoded, err, wire)
	}
}

func TestHTTP10StatusLineReplaysSharedHWEB23Vectors(t *testing.T) {
	fixture := loadHTTP10StatusLineFixture(t)
	for _, test := range fixture.Accepted {
		t.Run("accepted/"+test.ID, func(t *testing.T) {
			wire := decodeHTTP10StatusHex(t, test.WireHex)
			reason := decodeHTTP10StatusHex(t, test.ReasonHex)
			want := historicalweb.HTTP10StatusLine{StatusCode: test.StatusCode, Reason: string(reason)}
			got, err := historicalweb.ParseHTTP10StatusLine(wire)
			if err != nil || got != want {
				t.Fatalf("parse returned %#v, %v; want %#v", got, err, want)
			}
			encoded, err := historicalweb.EncodeHTTP10StatusLine(test.StatusCode, string(reason))
			if err != nil || !bytes.Equal(encoded, wire) {
				t.Fatalf("encode returned % x, %v; want % x", encoded, err, wire)
			}
			checkHTTP10StatusWire(t, wire)
		})
	}
	for _, test := range fixture.InvalidWire {
		t.Run("invalid-wire/"+test.ID, func(t *testing.T) { checkHTTP10StatusWire(t, decodeHTTP10StatusHex(t, test.WireHex)) })
	}
	for _, status := range fixture.InvalidStatus {
		if wire, err := historicalweb.EncodeHTTP10StatusLine(status, ""); !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) || wire != nil {
			t.Errorf("encoder accepted invalid status %d: % x, %v", status, wire, err)
		}
	}
	for _, reasonHex := range fixture.InvalidReasonHex {
		if wire, err := historicalweb.EncodeHTTP10StatusLine(200, string(decodeHTTP10StatusHex(t, reasonHex))); !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) || wire != nil {
			t.Errorf("encoder accepted invalid reason %x: % x, %v", reasonHex, wire, err)
		}
	}
}

func TestHTTP10StatusLineAllDecimalSpellings(t *testing.T) {
	checked, accepted := 0, 0
	for status := 0; status < 1000; status++ {
		wire := []byte(fmt.Sprintf("HTTP/1.0 %03d x\r\n", status))
		checkHTTP10StatusWire(t, wire)
		checked++
		if status >= 100 && status <= 599 {
			accepted++
			encoded, err := historicalweb.EncodeHTTP10StatusLine(status, "x")
			if err != nil || !bytes.Equal(encoded, wire) {
				t.Fatalf("status %03d encoded as % x, %v", status, encoded, err)
			}
		}
	}
	if checked != 1000 || accepted != 500 {
		t.Fatalf("decimal coverage checked=%d accepted=%d", checked, accepted)
	}
}

func http10StatusReasonOctetAllowed(octet byte) bool {
	return octet == '\t' || (octet >= 0x20 && octet != 0x7f)
}

func TestHTTP10StatusLineExhaustiveReasonOctetsAndPairs(t *testing.T) {
	checked, accepted := 0, 0
	for length := 0; length <= 2; length++ {
		count := 1
		for i := 0; i < length; i++ {
			count *= 256
		}
		for packed := 0; packed < count; packed++ {
			reason := make([]byte, length)
			value := packed
			for position := range reason {
				reason[position] = byte(value)
				value >>= 8
			}
			wire := append([]byte("HTTP/1.0 200 "), reason...)
			wire = append(wire, '\r', '\n')
			checkHTTP10StatusWire(t, wire)
			checked++
			valid := true
			for _, octet := range reason {
				valid = valid && http10StatusReasonOctetAllowed(octet)
			}
			if valid {
				accepted++
				encoded, err := historicalweb.EncodeHTTP10StatusLine(200, string(reason))
				if err != nil || !bytes.Equal(encoded, wire) {
					t.Fatalf("reason % x encoded as % x, %v", reason, encoded, err)
				}
			}
		}
	}
	if checked != 65793 || accepted != 1+224+224*224 {
		t.Fatalf("reason sequences checked=%d accepted=%d", checked, accepted)
	}
}

func TestHTTP10StatusLineEveryStructuralOctetAndSeams(t *testing.T) {
	base := []byte("HTTP/1.0 200 x\r\n")
	positions := append([]int{}, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15)
	checked := 0
	for _, position := range positions {
		for octet := 0; octet < 256; octet++ {
			candidate := append([]byte(nil), base...)
			candidate[position] = byte(octet)
			checkHTTP10StatusWire(t, candidate)
			checked++
		}
	}
	if checked != len(positions)*256 {
		t.Fatalf("structural octets checked=%d", checked)
	}

	seams := [][2]int{{8, 9}, {11, 12}, {12, 13}, {14, 15}}
	pairChecks := 0
	for _, seam := range seams {
		for first := 0; first < 256; first++ {
			for second := 0; second < 256; second++ {
				candidate := append([]byte(nil), base...)
				candidate[seam[0]], candidate[seam[1]] = byte(first), byte(second)
				checkHTTP10StatusWire(t, candidate)
				pairChecks++
			}
		}
	}
	if pairChecks != len(seams)*256*256 {
		t.Fatalf("seam pairs checked=%d", pairChecks)
	}

	for cut := 0; cut < len(base); cut++ {
		checkHTTP10StatusWire(t, base[:cut])
	}
	for octet := 0; octet < 256; octet++ {
		candidate := append(append([]byte(nil), base...), byte(octet))
		checkHTTP10StatusWire(t, candidate)
	}
}

func TestHTTP10StatusLineGeneratedRoundTripsAndArbitraryReasons(t *testing.T) {
	rng := rand.New(rand.NewSource(0x485745423334))
	allowed := make([]byte, 0, 224)
	for octet := 0; octet < 256; octet++ {
		if http10StatusReasonOctetAllowed(byte(octet)) {
			allowed = append(allowed, byte(octet))
		}
	}
	for index := 0; index < 512; index++ {
		status := 100 + rng.Intn(500)
		reason := make([]byte, rng.Intn(96))
		for position := range reason {
			reason[position] = allowed[rng.Intn(len(allowed))]
		}
		encoded, err := historicalweb.EncodeHTTP10StatusLine(status, string(reason))
		if err != nil {
			t.Fatal(err)
		}
		got, err := historicalweb.ParseHTTP10StatusLine(encoded)
		if err != nil || got != (historicalweb.HTTP10StatusLine{StatusCode: status, Reason: string(reason)}) {
			t.Fatalf("constructed round trip returned %#v, %v", got, err)
		}
	}
	for index := 0; index < 512; index++ {
		wire := make([]byte, rng.Intn(96))
		_, _ = rng.Read(wire)
		checkHTTP10StatusWire(t, wire)
	}
}

func TestHTTP10StatusLineOutputOwnershipAndNoInputMutation(t *testing.T) {
	wire := []byte("HTTP/1.0 299 \t\x80\xff \r\n")
	original := append([]byte(nil), wire...)
	parsed, err := historicalweb.ParseHTTP10StatusLine(wire)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(wire, original) {
		t.Fatal("parser modified caller input")
	}
	for index := range wire {
		wire[index] = 0
	}
	if parsed != (historicalweb.HTTP10StatusLine{StatusCode: 299, Reason: "\t\x80\xff "}) {
		t.Fatalf("parsed reason aliased caller storage: %#v", parsed)
	}
	first, err := historicalweb.EncodeHTTP10StatusLine(parsed.StatusCode, parsed.Reason)
	if err != nil {
		t.Fatal(err)
	}
	second, err := historicalweb.EncodeHTTP10StatusLine(parsed.StatusCode, parsed.Reason)
	if err != nil {
		t.Fatal(err)
	}
	for index := range first {
		first[index] = 0
	}
	if !bytes.Equal(second, []byte("HTTP/1.0 299 \t\x80\xff \r\n")) {
		t.Fatalf("encoder reused returned storage: % x", second)
	}
}

func TestHTTP10StatusLineHWEB00ResponseRemainsSeparate(t *testing.T) {
	body := []byte("<TITLE>Old Web</TITLE>\r\nplain body")
	if got, err := historicalweb.DecodeHTTP09Response(body); err != nil || got != string(body) {
		t.Fatalf("legacy body behavior changed: %q, %v", got, err)
	}
	if _, err := historicalweb.ParseHTTP10StatusLine(body); !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) {
		t.Fatal("HWEB00 body was accepted as a status line")
	}
	if _, err := historicalweb.ParseHTTP10StatusLine(append([]byte("HTTP/1.0 200 OK\r\n"), body...)); !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) {
		t.Fatal("body suffix was accepted after status line")
	}
}

func TestHTTP10StatusLineLongReasonAndAtomicErrors(t *testing.T) {
	reason := bytes.Repeat([]byte{'z'}, 1<<16)
	wire := append([]byte("HTTP/1.0 200 "), reason...)
	wire = append(wire, '\r', '\n')
	checkHTTP10StatusWire(t, wire)
	for _, malformed := range [][]byte{nil, {}, []byte("HTTP/1.0 200"), []byte("HTTP/1.0 200 \n")} {
		got, err := historicalweb.ParseHTTP10StatusLine(malformed)
		if !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) || !reflect.DeepEqual(got, historicalweb.HTTP10StatusLine{}) {
			t.Errorf("invalid line returned partial result %#v, %v", got, err)
		}
	}
}

func FuzzHTTP10StatusLineRawWire(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("HTTP/1.0 200 OK\r\n"), []byte("HTTP/1.0 204 \r\n"),
		[]byte("HTTP/1.0 599 \t\x80\xff\r\n"), []byte("HTTP/1.0 099 \r\n"),
		[]byte("HTTP/1.0 600 \r\n"), []byte("HTTP/1.0 200 A\rB\r\n"),
		[]byte("HTTP/1.0 200 A\nB\r\n"), []byte("http/1.0 200 OK\r\n"),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, wire []byte) {
		if len(wire) > 8192 {
			t.Skip()
		}
		checkHTTP10StatusWire(t, wire)
	})
}

func FuzzHTTP10StatusLineStructuredEncoder(f *testing.F) {
	for _, seed := range []struct {
		status int
		reason string
	}{{200, "OK"}, {204, ""}, {299, "\t\x80\xff"}, {99, "bad"}, {600, ""}, {200, "\x00"}} {
		f.Add(seed.status, seed.reason)
	}
	f.Fuzz(func(t *testing.T, status int, reason string) {
		valid := status >= 100 && status <= 599
		for index := 0; index < len(reason); index++ {
			valid = valid && http10StatusReasonOctetAllowed(reason[index])
		}
		wire, err := historicalweb.EncodeHTTP10StatusLine(status, reason)
		if !valid {
			if !errors.Is(err, historicalweb.ErrInvalidHTTP10StatusLine) || wire != nil {
				t.Fatalf("invalid status/reason %d/% x returned % x, %v", status, []byte(reason), wire, err)
			}
			return
		}
		want := append([]byte(fmt.Sprintf("HTTP/1.0 %03d ", status)), []byte(reason)...)
		want = append(want, '\r', '\n')
		if err != nil || !bytes.Equal(wire, want) {
			t.Fatalf("valid fields encoded as % x, %v; want % x", wire, err, want)
		}
		got, err := historicalweb.ParseHTTP10StatusLine(wire)
		if err != nil || got != (historicalweb.HTTP10StatusLine{StatusCode: status, Reason: reason}) {
			t.Fatalf("encoded fields parsed as %#v, %v", got, err)
		}
	})
}
