package nandreadfaultschedule

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"os"
	"reflect"
	"strconv"
	"strings"
	"testing"
	"unicode/utf8"

	nand "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
)

const fixtureName = "nand-read-fault-schedule.json"
const fixtureCap = 64 * 1024
const fixtureDepth = 32
const fixtureSchema = "coding-adventures.database-media.nand-read-fault-schedule.v1"

type fixtureDoc struct {
	Schema string        `json:"schema"`
	Cases  []fixtureCase `json:"cases"`
}
type fixtureCase struct {
	Name   string        `json:"name"`
	Blocks int           `json:"blocks"`
	Pages  int           `json:"pages_per_block"`
	Events []Event       `json:"events"`
	Reads  []fixtureRead `json:"reads"`
}
type fixtureRead struct {
	Block    int             `json:"block"`
	Page     int             `json:"page"`
	Expected fixtureExpected `json:"expected"`
}
type fixtureExpected struct {
	Attempt  uint64  `json:"attempt"`
	Decision *string `json:"decision"`
	Error    *string `json:"error"`
}

// decodeFixture is the single bounded byte front door for ordinary replay and fuzzing.
func decodeFixture(raw []byte) (fixtureDoc, error) {
	if len(raw) > fixtureCap {
		return fixtureDoc{}, errors.New("fixture byte limit")
	}
	if !utf8.Valid(raw) {
		return fixtureDoc{}, errors.New("fixture UTF-8")
	}
	if err := validateFixtureTokens(raw); err != nil {
		return fixtureDoc{}, err
	}
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	var root any
	if err := decoder.Decode(&root); err != nil {
		return fixtureDoc{}, err
	}
	if err := requireFixtureEOF(decoder); err != nil {
		return fixtureDoc{}, err
	}
	if err := validateFixtureValue(root, 1); err != nil {
		return fixtureDoc{}, err
	}
	if err := validateFixtureShape(root); err != nil {
		return fixtureDoc{}, err
	}
	encoded, err := json.Marshal(root)
	if err != nil {
		return fixtureDoc{}, err
	}
	strict := json.NewDecoder(bytes.NewReader(encoded))
	strict.DisallowUnknownFields()
	var doc fixtureDoc
	if err := strict.Decode(&doc); err != nil {
		return fixtureDoc{}, err
	}
	if doc.Schema != fixtureSchema || len(doc.Cases) == 0 || len(doc.Cases) > 128 {
		return fixtureDoc{}, errors.New("fixture schema or case count")
	}
	for _, item := range doc.Cases {
		if item.Name == "" || item.Blocks < 1 || item.Blocks > maxBlocks || item.Pages < 1 || item.Pages > maxPagesPerBlock || len(item.Events) > maxEvents || len(item.Reads) > 4096 {
			return fixtureDoc{}, errors.New("fixture case bounds")
		}
		if _, err := New(item.Blocks, item.Pages, item.Events); err != nil {
			return fixtureDoc{}, err
		}
		for _, read := range item.Reads {
			if read.Expected.Decision == nil == (read.Expected.Error == nil) {
				return fixtureDoc{}, errors.New("expected requires exactly one decision or error")
			}
			if read.Expected.Decision != nil && *read.Expected.Decision != "pass_through" && *read.Expected.Decision != "retryable" {
				return fixtureDoc{}, errors.New("unknown decision")
			}
			if read.Expected.Error != nil && *read.Expected.Error != "invalid_block" && *read.Expected.Error != "invalid_page" && *read.Expected.Error != "attempt_limit" {
				return fixtureDoc{}, errors.New("unknown error")
			}
		}
	}
	return doc, nil
}

func validateFixtureTokens(raw []byte) error {
	d := json.NewDecoder(bytes.NewReader(raw))
	d.UseNumber()
	var walk func(json.Token, int) error
	walk = func(token json.Token, depth int) error {
		if depth > fixtureDepth {
			return errors.New("fixture depth")
		}
		delim, ok := token.(json.Delim)
		if !ok {
			return nil
		}
		switch delim {
		case '{':
			seen := map[string]bool{}
			for d.More() {
				keyToken, err := d.Token()
				if err != nil {
					return err
				}
				key, ok := keyToken.(string)
				if !ok {
					return errors.New("object key")
				}
				if seen[key] {
					return errors.New("duplicate fixture key")
				}
				seen[key] = true
				child, err := d.Token()
				if err != nil {
					return err
				}
				if err := walk(child, depth+1); err != nil {
					return err
				}
			}
			end, err := d.Token()
			if err != nil || end != json.Delim('}') {
				return errors.New("unterminated fixture object")
			}
		case '[':
			for d.More() {
				child, err := d.Token()
				if err != nil {
					return err
				}
				if err := walk(child, depth+1); err != nil {
					return err
				}
			}
			end, err := d.Token()
			if err != nil || end != json.Delim(']') {
				return errors.New("unterminated fixture array")
			}
		default:
			return errors.New("unexpected fixture delimiter")
		}
		return nil
	}
	root, err := d.Token()
	if err != nil {
		return err
	}
	if root != json.Delim('{') {
		return errors.New("fixture root object")
	}
	if err := walk(root, 1); err != nil {
		return err
	}
	return requireFixtureEOF(d)
}

func requireFixtureEOF(d *json.Decoder) error {
	var extra any
	if err := d.Decode(&extra); err != io.EOF {
		return errors.New("trailing fixture data")
	}
	return nil
}

func validateFixtureValue(value any, depth int) error {
	if depth > fixtureDepth {
		return errors.New("fixture depth")
	}
	switch v := value.(type) {
	case map[string]any:
		for key, child := range v {
			if err := validateFixtureValue(child, depth+1); err != nil {
				return err
			}
			if key == "" {
				return errors.New("empty key")
			}
		}
	case []any:
		for _, child := range v {
			if err := validateFixtureValue(child, depth+1); err != nil {
				return err
			}
		}
	case json.Number:
		n, err := strconv.ParseInt(string(v), 10, 64)
		if err != nil || n < -int64(maxAttempt) || n > int64(maxAttempt) {
			return errors.New("fixture safe integer")
		}
	case string, bool, nil:
	default:
		return errors.New("unexpected fixture token")
	}
	return nil
}

func validateFixtureShape(root any) error {
	document, err := exactObject(root, "schema", "cases")
	if err != nil {
		return err
	}
	if _, ok := document["schema"].(string); !ok {
		return errors.New("schema must be a string")
	}
	cases, err := fixtureArray(document["cases"])
	if err != nil {
		return err
	}
	for _, rawCase := range cases {
		item, err := exactObject(rawCase, "name", "blocks", "pages_per_block", "events", "reads")
		if err != nil {
			return err
		}
		if _, ok := item["name"].(string); !ok {
			return errors.New("case name must be a string")
		}
		if err := fixtureInt32Token(item["blocks"]); err != nil {
			return err
		}
		if err := fixtureInt32Token(item["pages_per_block"]); err != nil {
			return err
		}
		events, err := fixtureArray(item["events"])
		if err != nil {
			return err
		}
		for _, rawEvent := range events {
			event, err := exactObject(rawEvent, "attempt", "block", "page")
			if err != nil {
				return err
			}
			for _, key := range []string{"attempt", "block", "page"} {
				if key != "attempt" {
					if err := fixtureInt32Token(event[key]); err != nil {
						return err
					}
					continue
				}
				if err := fixtureIntegerToken(event[key]); err != nil {
					return err
				}
			}
		}
		reads, err := fixtureArray(item["reads"])
		if err != nil {
			return err
		}
		for _, rawRead := range reads {
			read, err := exactObject(rawRead, "block", "page", "expected")
			if err != nil {
				return err
			}
			if err := fixtureInt32Token(read["block"]); err != nil {
				return err
			}
			if err := fixtureInt32Token(read["page"]); err != nil {
				return err
			}
			expected, ok := read["expected"].(map[string]any)
			if !ok {
				return errors.New("expected result must be an object")
			}
			if _, ok := expected["attempt"]; !ok {
				return errors.New("expected attempt missing")
			}
			if err := fixtureIntegerToken(expected["attempt"]); err != nil {
				return err
			}
			_, hasDecision := expected["decision"]
			_, hasError := expected["error"]
			if hasDecision == hasError {
				return errors.New("expected exactly one decision or error")
			}
			if hasDecision {
				if _, ok := expected["decision"].(string); !ok {
					return errors.New("decision must be a string")
				}
				if _, err := exactObject(expected, "attempt", "decision"); err != nil {
					return err
				}
			} else {
				if _, ok := expected["error"].(string); !ok {
					return errors.New("error must be a string")
				}
				if _, err := exactObject(expected, "attempt", "error"); err != nil {
					return err
				}
			}
		}
	}
	return nil
}

func exactObject(value any, required ...string) (map[string]any, error) {
	object, ok := value.(map[string]any)
	if !ok {
		return nil, errors.New("fixture value must be an object")
	}
	if len(object) != len(required) {
		return nil, errors.New("fixture object has missing or unknown keys")
	}
	for _, key := range required {
		if _, ok := object[key]; !ok {
			return nil, errors.New("fixture object has missing key")
		}
	}
	return object, nil
}

func fixtureArray(value any) ([]any, error) {
	array, ok := value.([]any)
	if !ok {
		return nil, errors.New("fixture field must be an array")
	}
	return array, nil
}
func fixtureIntegerToken(value any) error {
	if _, ok := value.(json.Number); !ok {
		return errors.New("fixture integer has wrong token kind")
	}
	return nil
}

func fixtureInt32Token(value any) error {
	number, ok := value.(json.Number)
	if !ok {
		return errors.New("fixture address integer has wrong token kind")
	}
	parsed, err := strconv.ParseInt(string(number), 10, 32)
	if err != nil || parsed < -1<<31 || parsed > 1<<31-1 {
		return errors.New("fixture address integer outside signed 32-bit range")
	}
	return nil
}

func canonicalFixture(t testing.TB) []byte {
	t.Helper()
	data, err := os.ReadFile("../../../../code/specs/fixtures/database-media-v1/" + fixtureName)
	if err != nil {
		t.Fatal(err)
	}
	if len(data) > fixtureCap {
		t.Fatal("canonical fixture over cap")
	}
	return data
}

func TestCanonicalFixtureModelFirstReplay(t *testing.T) {
	doc, err := decodeFixture(canonicalFixture(t))
	if err != nil {
		t.Fatal(err)
	}
	if err := validateFixtureModel(doc); err != nil {
		t.Fatalf("independent model: %v", err)
	}
	for _, tc := range doc.Cases {
		schedule, _ := New(tc.Blocks, tc.Pages, tc.Events)
		for i, read := range tc.Reads {
			next, decision, callErr := schedule.Advance(read.Block, read.Page)
			if next.Attempt() != read.Expected.Attempt || !fixtureExpectationMatches(read.Expected, decision, callErr) {
				t.Fatalf("runtime mismatch case %q step %d: %d/%d/%v", tc.Name, i, next.Attempt(), decision, callErr)
			}
			schedule = next
		}
	}
}

func validateFixtureModel(doc fixtureDoc) error {
	for _, tc := range doc.Cases {
		model := newModelSchedule(tc.Blocks, tc.Pages, tc.Events)
		for i, read := range tc.Reads {
			modelNext, wantDecision, wantErr := oracleAdvance(model, read.Block, read.Page)
			if modelNext.attempt != read.Expected.Attempt || !fixtureExpectationMatches(read.Expected, wantDecision, wantErr) {
				return errors.New("case " + tc.Name + " step " + strconv.Itoa(i) + " differs from model")
			}
			model = modelNext
		}
	}
	return nil
}

func fixtureExpectationMatches(expected fixtureExpected, decision Decision, err error) bool {
	if expected.Decision != nil {
		if err != nil {
			return false
		}
		actual := "pass_through"
		if decision == Retryable {
			actual = "retryable"
		}
		return *expected.Decision == actual
	}
	if err == nil {
		return false
	}
	names := map[string]error{"invalid_block": ErrBlock, "invalid_page": ErrPage, "attempt_limit": ErrAttemptLimit}
	return errors.Is(err, names[*expected.Error])
}

func TestFixtureRejectsMalformedAndUntrustedExpectations(t *testing.T) {
	base := string(canonicalFixture(t))
	mutations := []string{
		strings.Replace(base, `"schema"`, `"SCHEMA"`, 1),
		strings.Replace(base, `"schema":`, `"schema":"x","schema":`, 1),
		strings.Replace(base, `"schema":`, `"schema":"x","sch\\u0065ma":`, 1),
		strings.Replace(base, `"attempt": 1`, `"attempt": 1.0`, 1),
		strings.Replace(base, `"attempt": 1`, `"attempt": 9007199254740992`, 1),
		strings.Replace(base, `"block": 2`, `"block": 2147483648`, 1),
		strings.Replace(base, `"block": 2`, `"block": -2147483649`, 1),
		strings.Replace(base, `"page": -1`, `"page": 2147483648`, 1),
		strings.Replace(base, `"page": -1`, `"page": -2147483649`, 1),
		strings.Replace(base, `"attempt": 1, "block": 0, "page": 0`, `"attempt": 1, "block": 2147483648, "page": 0`, 1),
		strings.Replace(base, `"pass_through"`, `"not-a-decision"`, 1),
		strings.Replace(base, `"blocks": 2`, `"blocks": null`, 1),
		strings.Replace(base, `"page": 0`, `"page": null`, 1),
		strings.Replace(base, `"reads": [`, `"reads": null`, 1),
		strings.Replace(base, `"expected": {`, `"expected": {"extra": 0,`, 1),
	}
	for i, raw := range mutations {
		if raw == base {
			t.Fatalf("mutation %d missed its anchor", i)
		}
		if _, err := decodeFixture([]byte(raw)); err == nil {
			t.Fatalf("malformed mutation %d accepted", i)
		}
	}
	if _, err := decodeFixture(append([]byte{0xff}, []byte(base)...)); err == nil {
		t.Fatal("invalid UTF-8 accepted")
	}
	if _, err := decodeFixture(bytes.Repeat([]byte{' '}, fixtureCap+1)); err == nil {
		t.Fatal("oversize fixture accepted")
	}
	deep := `{"schema":"coding-adventures.database-media.nand-read-fault-schedule.v1","cases":` + strings.Repeat("[", fixtureDepth+2) + `0` + strings.Repeat("]", fixtureDepth+2) + `}`
	if _, err := decodeFixture([]byte(deep)); err == nil {
		t.Fatal("overdeep fixture accepted")
	}
	if _, err := decodeFixture([]byte(`{"schema":"x","cases":[]} {}`)); err == nil {
		t.Fatal("trailing object accepted")
	}
	// A well-typed but wrong declared result passes decoding and is rejected by
	// the independent model before runtime replay.
	corrupt := strings.Replace(base, `"decision": "pass_through"`, `"decision": "retryable"`, 1)
	if corrupt == base {
		t.Fatal("expected-result mutation missed")
	}
	doc, err := decodeFixture([]byte(corrupt))
	if err != nil {
		t.Fatal(err)
	}
	if doc.Cases[0].Reads[0].Expected.Decision == nil || *doc.Cases[0].Reads[0].Expected.Decision != "retryable" {
		t.Fatal("corrupt declaration was not decoded")
	}
	if err := validateFixtureModel(doc); err == nil {
		t.Fatal("model accepted corrupted expected decision")
	}
}

func TestFixtureAcceptsSignedInt32AddressBoundaries(t *testing.T) {
	base := string(canonicalFixture(t))
	for _, field := range []struct{ source, key string }{{`"block": 2`, `"block": `}, {`"page": -1`, `"page": `}} {
		for _, boundary := range []string{"2147483647", "-2147483648"} {
			raw := strings.Replace(base, field.source, field.key+boundary, 1)
			if raw == base {
				t.Fatalf("field %s boundary %s replacement missed anchor", field.key, boundary)
			}
			doc, err := decodeFixture([]byte(raw))
			if err != nil {
				t.Fatalf("field %s boundary %s refused: %v", field.key, boundary, err)
			}
			if err := validateFixtureModel(doc); err != nil {
				t.Fatalf("field %s boundary %s model mismatch: %v", field.key, boundary, err)
			}
		}
	}
}

func FuzzReadFaultFixture(f *testing.F) {
	seed := canonicalFixture(f)
	f.Add(seed)
	f.Add([]byte(`{"schema":"coding-adventures.database-media.nand-read-fault-schedule.v1","cases":[]}`))
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > fixtureCap {
			return
		}
		doc, err := decodeFixture(raw)
		if err != nil {
			return
		}
		if err := validateFixtureModel(doc); err != nil {
			return
		}
		for _, tc := range doc.Cases {
			model := newModelSchedule(tc.Blocks, tc.Pages, tc.Events)
			for i, read := range tc.Reads {
				next, decision, wantErr := oracleAdvance(model, read.Block, read.Page)
				if next.attempt != read.Expected.Attempt || !fixtureExpectationMatches(read.Expected, decision, wantErr) {
					return
				}
				model = next
				_ = i
			}
			runtime, _ := New(tc.Blocks, tc.Pages, tc.Events)
			for _, read := range tc.Reads {
				next, decision, gotErr := runtime.Advance(read.Block, read.Page)
				if next.Attempt() != read.Expected.Attempt || !fixtureExpectationMatches(read.Expected, decision, gotErr) {
					t.Fatal("accepted model trace disagrees with runtime")
				}
				runtime = next
			}
		}
	})
}

func TestScheduleComposesWithLogicalNANDReadWithoutTouchingDevice(t *testing.T) {
	geometry := nand.Geometry{Blocks: 1, PagesPerBlock: 2, PageSizeBytes: 4}
	device, err := nand.New(nand.Config{Geometry: geometry})
	if err != nil {
		t.Fatal(err)
	}
	first := []byte{0xFE, 0xFD, 0xFB, 0xF7}
	second := []byte{0xEF, 0xDF, 0xBF, 0x7F}
	if err := device.Program(0, 0, first); err != nil {
		t.Fatal(err)
	}
	if err := device.Program(0, 1, second); err != nil {
		t.Fatal(err)
	}
	before, err := device.Snapshot()
	if err != nil {
		t.Fatal(err)
	}
	inputEvents := []Event{{Attempt: 1, Block: 0, Page: 0}, {Attempt: 2, Block: 0, Page: 1}}
	schedule, err := New(1, 2, inputEvents)
	if err != nil {
		t.Fatal(err)
	}
	inputEvents[0].Page = 1
	mediaReads := 0
	for _, page := range []int{0, 1, 1} {
		next, decision, callErr := schedule.Advance(0, page)
		if callErr != nil {
			t.Fatal(callErr)
		}
		schedule = next
		if decision == Retryable {
			continue
		}
		mediaReads++
		got, readErr := device.Read(0, page)
		if readErr != nil {
			t.Fatal(readErr)
		}
		want := second
		if page == 0 {
			want = first
		}
		if !bytes.Equal(got, want) {
			t.Fatalf("page %d data %x, want %x", page, got, want)
		}
		got[0] ^= 0xff
	}
	if mediaReads != 1 {
		t.Fatalf("media reads=%d, want only final pass-through", mediaReads)
	}
	after, err := device.Snapshot()
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(after, before) {
		t.Fatal("read schedule or returned bytes changed NAND state")
	}
}
