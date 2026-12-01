package nandfactorybadblocks

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"math/rand"
	"os"
	"reflect"
	"strconv"
	"strings"
	"testing"
	"unicode/utf8"

	nand "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	faultschedule "github.com/adhithyan15/coding-adventures/code/packages/go/nand-read-fault-schedule"
)

const (
	factoryFixturePath  = "../../../specs/fixtures/database-media-v1/nand-factory-bad-blocks.json"
	factorySchema       = "coding-adventures.database-media.nand-factory-bad-blocks.v1"
	factoryFixtureLimit = 64 * 1024
	factoryFixtureDepth = 32
	maxPortableCounter  = uint64(9_007_199_254_740_991)
)

type fixtureDocument struct {
	Schema string        `json:"schema"`
	Cases  []fixtureCase `json:"cases"`
}
type fixtureCase struct {
	Name      string         `json:"name"`
	Blocks    int32          `json:"blocks"`
	Pages     int32          `json:"pages_per_block"`
	BadBlocks []int32        `json:"bad_blocks"`
	Events    []fixtureEvent `json:"events"`
	Reads     []fixtureRead  `json:"reads"`
}
type fixtureEvent struct {
	Attempt uint64 `json:"attempt"`
	Block   int32  `json:"block"`
	Page    int32  `json:"page"`
}
type fixtureRead struct {
	Block    int32           `json:"block"`
	Page     int32           `json:"page"`
	Expected fixtureExpected `json:"expected"`
}
type fixtureExpected struct {
	Attempt   *uint64 `json:"attempt"`
	Outcome   string  `json:"outcome"`
	MediaRead *bool   `json:"media_read"`
}

func decodeFactoryFixture(raw []byte) (fixtureDocument, error) {
	if len(raw) > factoryFixtureLimit {
		return fixtureDocument{}, errors.New("fixture exceeds byte limit")
	}
	if !utf8.Valid(raw) {
		return fixtureDocument{}, errors.New("fixture is not UTF-8")
	}
	if err := validateFactoryTokens(raw); err != nil {
		return fixtureDocument{}, err
	}
	d := json.NewDecoder(bytes.NewReader(raw))
	d.UseNumber()
	var root any
	if err := d.Decode(&root); err != nil {
		return fixtureDocument{}, err
	}
	if err := fixtureEOF(d); err != nil {
		return fixtureDocument{}, err
	}
	if err := validateFactoryValues(root, 1); err != nil {
		return fixtureDocument{}, err
	}
	if err := validateFactoryShape(root); err != nil {
		return fixtureDocument{}, err
	}
	encoded, err := json.Marshal(root)
	if err != nil {
		return fixtureDocument{}, err
	}
	strict := json.NewDecoder(bytes.NewReader(encoded))
	strict.DisallowUnknownFields()
	var document fixtureDocument
	if err := strict.Decode(&document); err != nil {
		return fixtureDocument{}, err
	}
	if document.Schema != factorySchema || len(document.Cases) == 0 || len(document.Cases) > 128 {
		return fixtureDocument{}, errors.New("fixture schema or case count")
	}
	for _, tc := range document.Cases {
		if tc.Name == "" || tc.Blocks < 1 || tc.Blocks > 1024 || tc.Pages < 1 || tc.Pages > 256 || len(tc.Reads) > 4096 || len(tc.Events) > 4096 {
			return fixtureDocument{}, errors.New("fixture case bounds")
		}
		bad := make([]int, len(tc.BadBlocks))
		for i, block := range tc.BadBlocks {
			bad[i] = int(block)
		}
		if _, err := New(int(tc.Blocks), int(tc.Pages), bad); err != nil {
			return fixtureDocument{}, err
		}
		events := make([]faultschedule.Event, len(tc.Events))
		for i, event := range tc.Events {
			events[i] = faultschedule.Event{Attempt: event.Attempt, Block: int(event.Block), Page: int(event.Page)}
		}
		if _, err := faultschedule.New(int(tc.Blocks), int(tc.Pages), events); err != nil {
			return fixtureDocument{}, err
		}
		for _, read := range tc.Reads {
			if read.Expected.Attempt == nil || read.Expected.MediaRead == nil {
				return fixtureDocument{}, errors.New("expected attempt and media_read are required")
			}
			switch read.Expected.Outcome {
			case "invalid_block", "invalid_page", "factory_bad_block", "retryable", "read":
			default:
				return fixtureDocument{}, errors.New("unknown read outcome")
			}
			if *read.Expected.MediaRead != (read.Expected.Outcome == "read") {
				return fixtureDocument{}, errors.New("media_read disagrees with outcome")
			}
		}
	}
	return document, nil
}

func validateFactoryTokens(raw []byte) error {
	d := json.NewDecoder(bytes.NewReader(raw))
	d.UseNumber()
	root, err := d.Token()
	if err != nil {
		return err
	}
	if root != json.Delim('{') {
		return errors.New("fixture root must be object")
	}
	var walk func(json.Token, int) error
	walk = func(token json.Token, depth int) error {
		if depth > factoryFixtureDepth {
			return errors.New("fixture exceeds nesting budget")
		}
		delim, ok := token.(json.Delim)
		if !ok {
			return nil
		}
		switch delim {
		case '{':
			seen := map[string]bool{}
			for d.More() {
				keyToken, e := d.Token()
				if e != nil {
					return e
				}
				key, ok := keyToken.(string)
				if !ok {
					return errors.New("fixture object key kind")
				}
				if seen[key] {
					return errors.New("fixture duplicate key")
				}
				seen[key] = true
				child, e := d.Token()
				if e != nil {
					return e
				}
				if e = walk(child, depth+1); e != nil {
					return e
				}
			}
			end, e := d.Token()
			if e != nil || end != json.Delim('}') {
				return errors.New("fixture object terminator")
			}
		case '[':
			for d.More() {
				child, e := d.Token()
				if e != nil {
					return e
				}
				if e = walk(child, depth+1); e != nil {
					return e
				}
			}
			end, e := d.Token()
			if e != nil || end != json.Delim(']') {
				return errors.New("fixture array terminator")
			}
		default:
			return errors.New("fixture delimiter")
		}
		return nil
	}
	if err := walk(root, 1); err != nil {
		return err
	}
	return fixtureEOF(d)
}
func fixtureEOF(d *json.Decoder) error {
	var extra json.RawMessage
	if err := d.Decode(&extra); err != io.EOF {
		return errors.New("fixture has trailing data")
	}
	return nil
}

func validateFactoryValues(value any, depth int) error {
	if depth > factoryFixtureDepth {
		return errors.New("fixture exceeds nesting budget")
	}
	switch v := value.(type) {
	case map[string]any:
		for _, child := range v {
			if err := validateFactoryValues(child, depth+1); err != nil {
				return err
			}
		}
	case []any:
		for _, child := range v {
			if err := validateFactoryValues(child, depth+1); err != nil {
				return err
			}
		}
	case json.Number:
		n, err := strconv.ParseInt(string(v), 10, 64)
		if err != nil || n < -int64(maxPortableCounter) || n > int64(maxPortableCounter) {
			return errors.New("fixture number outside portable integer range")
		}
	case string, bool, nil:
	default:
		return errors.New("unexpected fixture token")
	}
	return nil
}

func validateFactoryShape(root any) error {
	doc, err := exactFactoryObject(root, "schema", "cases")
	if err != nil {
		return err
	}
	if _, ok := doc["schema"].(string); !ok {
		return errors.New("schema token kind")
	}
	cases, err := factoryArray(doc["cases"])
	if err != nil {
		return err
	}
	for _, rawCase := range cases {
		tc, err := exactFactoryObject(rawCase, "name", "blocks", "pages_per_block", "bad_blocks", "events", "reads")
		if err != nil {
			return err
		}
		if _, ok := tc["name"].(string); !ok {
			return errors.New("case name token kind")
		}
		if err := factoryAddress(tc["blocks"]); err != nil {
			return err
		}
		if err := factoryAddress(tc["pages_per_block"]); err != nil {
			return err
		}
		bad, err := factoryArray(tc["bad_blocks"])
		if err != nil {
			return err
		}
		for _, block := range bad {
			if err := factoryAddress(block); err != nil {
				return err
			}
		}
		events, err := factoryArray(tc["events"])
		if err != nil {
			return err
		}
		for _, rawEvent := range events {
			event, err := exactFactoryObject(rawEvent, "attempt", "block", "page")
			if err != nil {
				return err
			}
			if err := factoryUnsigned(event["attempt"]); err != nil {
				return err
			}
			if err := factoryAddress(event["block"]); err != nil {
				return err
			}
			if err := factoryAddress(event["page"]); err != nil {
				return err
			}
		}
		reads, err := factoryArray(tc["reads"])
		if err != nil {
			return err
		}
		for _, rawRead := range reads {
			read, err := exactFactoryObject(rawRead, "block", "page", "expected")
			if err != nil {
				return err
			}
			if err := factoryAddress(read["block"]); err != nil {
				return err
			}
			if err := factoryAddress(read["page"]); err != nil {
				return err
			}
			expected, err := exactFactoryObject(read["expected"], "attempt", "outcome", "media_read")
			if err != nil {
				return err
			}
			if err := factoryUnsigned(expected["attempt"]); err != nil {
				return err
			}
			if _, ok := expected["outcome"].(string); !ok {
				return errors.New("outcome token kind")
			}
			if _, ok := expected["media_read"].(bool); !ok {
				return errors.New("media_read token kind")
			}
		}
	}
	return nil
}
func exactFactoryObject(value any, keys ...string) (map[string]any, error) {
	object, ok := value.(map[string]any)
	if !ok {
		return nil, errors.New("fixture value must be object")
	}
	if len(object) != len(keys) {
		return nil, errors.New("fixture object has missing or unknown keys")
	}
	for _, key := range keys {
		if _, ok := object[key]; !ok {
			return nil, errors.New("fixture object missing key")
		}
	}
	return object, nil
}
func factoryArray(value any) ([]any, error) {
	array, ok := value.([]any)
	if !ok {
		return nil, errors.New("fixture array token kind")
	}
	return array, nil
}
func factoryAddress(value any) error {
	number, ok := value.(json.Number)
	if !ok {
		return errors.New("address must be integer token")
	}
	if _, err := strconv.ParseInt(string(number), 10, 32); err != nil {
		return errors.New("address outside signed 32-bit range")
	}
	return nil
}
func factoryUnsigned(value any) error {
	number, ok := value.(json.Number)
	if !ok {
		return errors.New("counter must be integer token")
	}
	n, err := strconv.ParseUint(string(number), 10, 64)
	if err != nil || n > maxPortableCounter {
		return errors.New("counter outside portable unsigned range")
	}
	return nil
}

func readFactoryFixture(t testing.TB) []byte {
	t.Helper()
	raw, err := os.ReadFile(factoryFixturePath)
	if err != nil {
		t.Fatal(err)
	}
	if len(raw) > factoryFixtureLimit {
		t.Fatal("canonical fixture exceeds cap")
	}
	return raw
}

type scheduleModel struct {
	attempt uint64
	events  []fixtureEvent
	next    int
}

func modelCommand(tc fixtureCase, state scheduleModel, block, page int) (scheduleModel, string, bool) {
	if block < 0 || block >= int(tc.Blocks) {
		return state, "invalid_block", false
	}
	if page < 0 || page >= int(tc.Pages) {
		return state, "invalid_page", false
	}
	state.attempt++
	retry := false
	if state.next < len(state.events) && state.events[state.next].Attempt == state.attempt {
		event := state.events[state.next]
		retry = event.Block == int32(block) && event.Page == int32(page)
		state.next++
	}
	if containsBad(tc.BadBlocks, int32(block)) {
		return state, "factory_bad_block", false
	}
	if retry {
		return state, "retryable", false
	}
	return state, "read", true
}
func containsBad(bad []int32, block int32) bool {
	for _, candidate := range bad {
		if candidate == block {
			return true
		}
	}
	return false
}
func fixtureModel(doc fixtureDocument) error {
	for _, tc := range doc.Cases {
		model := scheduleModel{events: tc.Events}
		for step, read := range tc.Reads {
			next, outcome, media := modelCommand(tc, model, int(read.Block), int(read.Page))
			if next.attempt != *read.Expected.Attempt || outcome != read.Expected.Outcome || media != *read.Expected.MediaRead {
				return errors.New("case " + tc.Name + " step " + strconv.Itoa(step) + " differs from independent model")
			}
			model = next
		}
	}
	return nil
}

func TestCanonicalFactoryFixtureModelFirstReplay(t *testing.T) {
	doc, err := decodeFactoryFixture(readFactoryFixture(t))
	if err != nil {
		t.Fatal(err)
	}
	if err := fixtureModel(doc); err != nil {
		t.Fatalf("independent model rejected vector: %v", err)
	}
	for _, tc := range doc.Cases {
		runFixtureComposition(t, tc)
	}
}

func TestFactoryFixtureRejectsMalformedAndUntrustedDeclarations(t *testing.T) {
	base := string(readFactoryFixture(t))
	mutations := []string{
		strings.Replace(base, `"schema"`, `"SCHEMA"`, 1), strings.Replace(base, `"schema":`, `"schema":"x","schema":`, 1), strings.Replace(base, `"blocks": 2`, `"blocks": 2147483648`, 1), strings.Replace(base, `"block": 2`, `"block": -2147483649`, 1), strings.Replace(base, `"attempt": 1`, `"attempt": 9007199254740992`, 1), strings.Replace(base, `"media_read": false`, `"media_read": null`, 1), strings.Replace(base, `"outcome": "read"`, `"outcome": "unknown"`, 1),
		strings.Replace(base, `"schema":`, `"schema":"x","sch\u0065ma":`, 1),
		strings.Replace(base, `"attempt": 1`, `"attempt": 1.0`, 1),
		strings.Replace(base, `"attempt": 1, "block": 1, "page": 0`, `"attempt": 1, "block": 2147483648, "page": 0`, 1),
		strings.Replace(base, `"page": -1`, `"page": 2147483648`, 1),
	}
	for index, raw := range mutations {
		if raw == base {
			t.Fatalf("malformed replacement %d missed anchor", index)
		}
		if _, err := decodeFactoryFixture([]byte(raw)); err == nil {
			t.Fatalf("malformed replacement %d accepted", index)
		}
	}
	if _, err := decodeFactoryFixture(append([]byte{0xff}, []byte(base)...)); err == nil {
		t.Fatal("invalid UTF-8 accepted")
	}
	if _, err := decodeFactoryFixture(bytes.Repeat([]byte{' '}, factoryFixtureLimit+1)); err == nil {
		t.Fatal("oversize fixture accepted")
	}
	deep := `{"schema":"x","cases":` + strings.Repeat("[", factoryFixtureDepth+3) + `0` + strings.Repeat("]", factoryFixtureDepth+3) + `}`
	if _, err := decodeFactoryFixture([]byte(deep)); err == nil {
		t.Fatal("deep fixture accepted")
	}
	corrupt := strings.Replace(base, `"outcome": "read", "media_read": true`, `"outcome": "factory_bad_block", "media_read": false`, 1)
	doc, err := decodeFactoryFixture([]byte(corrupt))
	if err == nil {
		if err := fixtureModel(doc); err == nil {
			t.Fatal("model accepted corrupted result")
		}
	} else {
		t.Fatalf("well-shaped corruption should reach model gate: %v", err)
	}
}

func TestFactoryFixtureAcceptsSignedInt32AddressEdges(t *testing.T) {
	base := string(readFactoryFixture(t))
	for _, field := range []struct{ source, key string }{{`"block": 2`, `"block": `}, {`"page": -1`, `"page": `}} {
		for _, edge := range []string{"2147483647", "-2147483648"} {
			raw := strings.Replace(base, field.source, field.key+edge, 1)
			if raw == base {
				t.Fatalf("address edge replacement missed %s", field.key)
			}
			doc, err := decodeFactoryFixture([]byte(raw))
			if err != nil {
				t.Fatalf("%s edge %s refused: %v", field.key, edge, err)
			}
			if err := fixtureModel(doc); err != nil {
				t.Fatalf("%s edge %s differed from model: %v", field.key, edge, err)
			}
		}
	}
}

func TestFactoryFixtureAcceptsMaximumPortableAttempt(t *testing.T) {
	raw := []byte(`{"schema":"coding-adventures.database-media.nand-factory-bad-blocks.v1","cases":[{"name":"portable max","blocks":1,"pages_per_block":1,"bad_blocks":[],"events":[{"attempt":9007199254740991,"block":0,"page":0}],"reads":[]}]}`)
	doc, err := decodeFactoryFixture(raw)
	if err != nil {
		t.Fatalf("maximum portable attempt refused: %v", err)
	}
	if err := fixtureModel(doc); err != nil {
		t.Fatalf("maximum portable attempt differs from model: %v", err)
	}
}

func FuzzBadBlockFixture(f *testing.F) {
	f.Add(readFactoryFixture(f))
	f.Add([]byte(`{"schema":"coding-adventures.database-media.nand-factory-bad-blocks.v1","cases":[]}`))
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > factoryFixtureLimit {
			return
		}
		doc, err := decodeFactoryFixture(raw)
		if err != nil {
			return
		}
		if err := fixtureModel(doc); err != nil {
			return
		}
		for _, tc := range doc.Cases {
			runFixtureComposition(t, tc)
		}
	})
}

func FuzzBadBlockHistories(f *testing.F) {
	f.Add([]byte{5, 3, 0b001010, 0, 0, 2, 1, 4, 0, 2, 1, 0, 0})
	f.Add([]byte{1, 1, 0})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 512 || len(raw) < 3 {
			return
		}
		blocks := 1 + int(raw[0]%16)
		pages := 1 + int(raw[1]%8)
		bad := make([]int, 0)
		mask := raw[2]
		for block := 0; block < blocks; block++ {
			if mask&(1<<uint(block%8)) != 0 {
				bad = append(bad, block)
			}
		}
		profile, err := New(blocks, pages, bad)
		if err != nil {
			t.Fatal(err)
		}
		for offset := 3; offset+1 < len(raw); offset += 2 {
			block := int(raw[offset])%(blocks+2) - 1
			page := int(raw[offset+1])%(pages+2) - 1
			got := profile.CheckRead(block, page)
			want := oracleReadError(blocks, pages, bad, block, page)
			if !sameProfileError(got, want) {
				t.Fatalf("history address %d/%d: got %v want %v", block, page, got, want)
			}
		}
	})
}

func TestSeededFactoryAndScheduleComposition(t *testing.T) {
	const seed = 0x46414354
	rng := rand.New(rand.NewSource(seed))
	for history := 0; history < 1000; history++ {
		blocks := 2 + rng.Intn(6)
		pages := 1 + rng.Intn(4)
		bad := []int{blocks - 1}
		profile, err := New(blocks, pages, bad)
		if err != nil {
			t.Fatal(err)
		}
		events := make([]faultschedule.Event, 0)
		for attempt := uint64(1); attempt <= 16; attempt++ {
			if rng.Intn(5) == 0 {
				events = append(events, faultschedule.Event{Attempt: attempt, Block: rng.Intn(blocks), Page: rng.Intn(pages)})
			}
		}
		schedule, err := faultschedule.New(blocks, pages, events)
		if err != nil {
			t.Fatal(err)
		}
		model := scheduleModel{events: toFixtureEvents(events)}
		caseDef := fixtureCase{Blocks: int32(blocks), Pages: int32(pages), BadBlocks: []int32{int32(blocks - 1)}, Events: model.events}
		device, err := nand.New(nand.Config{Geometry: nand.Geometry{Blocks: blocks, PagesPerBlock: pages, PageSizeBytes: 2}})
		if err != nil {
			t.Fatal(err)
		}
		stored := map[[2]int][]byte{}
		for block := 0; block < blocks-1; block++ {
			for page := 0; page < pages; page++ {
				payload := pagePayload(block, page, 2)
				if err := device.Program(block, page, payload); err != nil {
					t.Fatal(err)
				}
				stored[[2]int{block, page}] = payload
			}
		}
		before, err := device.Snapshot()
		if err != nil {
			t.Fatal(err)
		}
		mediaReads := 0
		expectedReads := 0
		for step := 0; step < 32; step++ {
			block := rng.Intn(blocks+2) - 1
			page := rng.Intn(pages+2) - 1
			wantState, want, media := modelCommand(caseDef, model, block, page)
			if media {
				expectedReads++
			}
			next, decision, callErr := schedule.Advance(block, page)
			gotOutcome, gotMedia := scheduleOutcome(next, decision, callErr)
			if callErr == nil {
				schedule = next
				if profileErr := profile.CheckRead(block, page); errors.Is(profileErr, ErrFactoryBadBlock) {
					gotOutcome = "factory_bad_block"
					gotMedia = false
				} else if profileErr != nil {
					t.Fatalf("admitted address profile error=%v", profileErr)
				}
				if gotMedia {
					mediaReads++
					data, readErr := device.Read(block, page)
					if readErr != nil {
						t.Fatal(readErr)
					}
					if !bytes.Equal(data, stored[[2]int{block, page}]) {
						t.Fatalf("seed=%d history=%d read bytes=%x", seed, history, data)
					}
				}
			}
			if !sameProfileError(callErr, outcomeError(want)) || next.Attempt() != wantState.attempt || gotOutcome != want || gotMedia != media {
				t.Fatalf("seed=%d history=%d step=%d", seed, history, step)
			}
			model = wantState
		}
		after, err := device.Snapshot()
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(before, after) {
			t.Fatalf("seed=%d history=%d changed NAND bytes", seed, history)
		}
		if mediaReads != expectedReads {
			t.Fatalf("seed=%d history=%d media reads=%d want %d", seed, history, mediaReads, expectedReads)
		}
	}
}

func toFixtureEvents(events []faultschedule.Event) []fixtureEvent {
	result := make([]fixtureEvent, len(events))
	for i, e := range events {
		result[i] = fixtureEvent{Attempt: e.Attempt, Block: int32(e.Block), Page: int32(e.Page)}
	}
	return result
}
func scheduleOutcome(state faultschedule.Schedule, decision faultschedule.Decision, err error) (string, bool) {
	if err != nil {
		if errors.Is(err, faultschedule.ErrBlock) {
			return "invalid_block", false
		}
		if errors.Is(err, faultschedule.ErrPage) {
			return "invalid_page", false
		}
		return "unknown", false
	}
	if decision == faultschedule.Retryable {
		return "retryable", false
	}
	return "read", true
}
func outcomeError(outcome string) error {
	switch outcome {
	case "invalid_block":
		return faultschedule.ErrBlock
	case "invalid_page":
		return faultschedule.ErrPage
	}
	return nil
}

func runFixtureComposition(t testing.TB, tc fixtureCase) {
	t.Helper()
	bad := make([]int, len(tc.BadBlocks))
	for i, v := range tc.BadBlocks {
		bad[i] = int(v)
	}
	profile, err := New(int(tc.Blocks), int(tc.Pages), bad)
	if err != nil {
		t.Fatal(err)
	}
	events := make([]faultschedule.Event, len(tc.Events))
	for i, v := range tc.Events {
		events[i] = faultschedule.Event{Attempt: v.Attempt, Block: int(v.Block), Page: int(v.Page)}
	}
	schedule, err := faultschedule.New(int(tc.Blocks), int(tc.Pages), events)
	if err != nil {
		t.Fatal(err)
	}
	pageSize := 2
	device, err := nand.New(nand.Config{Geometry: nand.Geometry{Blocks: int(tc.Blocks), PagesPerBlock: int(tc.Pages), PageSizeBytes: pageSize}})
	if err != nil {
		t.Fatal(err)
	}
	stored := map[[2]int][]byte{}
	for block := 0; block < int(tc.Blocks); block++ {
		if containsBad(tc.BadBlocks, int32(block)) {
			continue
		}
		for page := 0; page < int(tc.Pages); page++ {
			payload := pagePayload(block, page, pageSize)
			if err := device.Program(block, page, payload); err != nil {
				t.Fatal(err)
			}
			stored[[2]int{block, page}] = payload
		}
	}
	before, err := device.Snapshot()
	if err != nil {
		t.Fatal(err)
	}
	mediaReads := 0
	for index, read := range tc.Reads {
		next, decision, callErr := schedule.Advance(int(read.Block), int(read.Page))
		outcome, readMedia := scheduleOutcome(next, decision, callErr)
		if callErr == nil {
			schedule = next
			if faultErr := profile.CheckRead(int(read.Block), int(read.Page)); errors.Is(faultErr, ErrFactoryBadBlock) {
				outcome = "factory_bad_block"
				readMedia = false
			} else if faultErr != nil {
				t.Fatalf("profile address error after admitted schedule: %v", faultErr)
			}
		}
		if readMedia {
			mediaReads++
			data, readErr := device.Read(int(read.Block), int(read.Page))
			if readErr != nil {
				t.Fatal(readErr)
			}
			if !bytes.Equal(data, stored[[2]int{int(read.Block), int(read.Page)}]) {
				t.Fatalf("case %q read %d bytes=%x", tc.Name, index, data)
			}
		}
		if read.Expected.Attempt == nil || next.Attempt() != *read.Expected.Attempt || outcome != read.Expected.Outcome || readMedia != *read.Expected.MediaRead {
			t.Fatalf("case %q read %d got %d/%s/media=%t want %d/%s/media=%t", tc.Name, index, next.Attempt(), outcome, readMedia, *read.Expected.Attempt, read.Expected.Outcome, *read.Expected.MediaRead)
		}
	}
	after, err := device.Snapshot()
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(before, after) {
		t.Fatalf("case %q read handling changed NAND snapshot", tc.Name)
	}
	wantReadCount := 0
	for _, read := range tc.Reads {
		if read.Expected.MediaRead != nil && *read.Expected.MediaRead {
			wantReadCount++
		}
	}
	if mediaReads != wantReadCount {
		t.Fatalf("case %q actual media reads=%d want %d", tc.Name, mediaReads, wantReadCount)
	}
}

func pagePayload(block, page, size int) []byte {
	result := make([]byte, size)
	for i := range result {
		result[i] = byte(0xff - ((block*17 + page*7 + i) & 0x7f))
	}
	return result
}

func TestPermanentBadBlockSuppressesMediaRead(t *testing.T) {
	tc := fixtureCase{Name: "permanent fault no fallthrough", Blocks: 2, Pages: 1, BadBlocks: []int32{1}, Reads: []fixtureRead{{Block: 1, Page: 0, Expected: fixtureExpected{Attempt: u64ptr(1), Outcome: "factory_bad_block", MediaRead: boolptr(false)}}}}
	runFixtureComposition(t, tc)
}
func TestCoincidentScheduledRetryIsConsumedByPermanentFault(t *testing.T) {
	tc := fixtureCase{Name: "coincident fault", Blocks: 2, Pages: 1, BadBlocks: []int32{1}, Events: []fixtureEvent{{Attempt: 1, Block: 1, Page: 0}}, Reads: []fixtureRead{{Block: 1, Page: 0, Expected: fixtureExpected{Attempt: u64ptr(1), Outcome: "factory_bad_block", MediaRead: boolptr(false)}}, {Block: 1, Page: 0, Expected: fixtureExpected{Attempt: u64ptr(2), Outcome: "factory_bad_block", MediaRead: boolptr(false)}}}}
	runFixtureComposition(t, tc)
}
func u64ptr(value uint64) *uint64 { return &value }
func boolptr(value bool) *bool    { return &value }
