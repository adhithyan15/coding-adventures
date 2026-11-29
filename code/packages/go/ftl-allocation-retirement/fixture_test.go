package ftlallocationretirement

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"unicode/utf8"
)

const (
	fixtureSchema = "coding-adventures.database-media.ftl-allocation-retirement.v1"
	fixtureLimit  = 64 * 1024
	fixtureDepth  = 32
	fixtureNodes  = 16_384
	maxSafeInt    = int64(9_007_199_254_740_991)
)

type retirementFixture struct {
	cases []retirementFixtureCase
}

type retirementFixtureCase struct {
	name          string
	physicalPages int64
	pagesPerBlock int64
	factoryBad    []int64
	steps         []retirementFixtureStep
}

type retirementFixtureStep struct {
	operation  string
	block      *int64
	occupancy  *Occupancy
	wantError  string
	wantStatus *string
	wantStates []string
	wantMask   []bool
}

func TestCanonicalFixtureModelFirst(t *testing.T) {
	fixture, err := parseFixture(mustFixture(t))
	if err != nil {
		t.Fatal(err)
	}
	if err := validateFixtureModel(fixture); err != nil {
		t.Fatalf("independent declaration model rejected canonical fixture: %v", err)
	}
	if err := replayFixture(fixture); err != nil {
		t.Fatalf("runtime replay disagrees after model validation: %v", err)
	}
}

func TestWellFormedWrongLateDeclarationFailsIndependentModelFirst(t *testing.T) {
	raw := mustFixture(t)
	anchor := `"retired"`
	index := bytes.LastIndex(raw, []byte(anchor))
	if index < 0 {
		t.Fatal("late status declaration anchor missing")
	}
	corrupt := append([]byte(nil), raw...)
	corrupt = append(corrupt[:index], append([]byte(`"available"`), corrupt[index+len(anchor):]...)...)
	fixture, err := parseFixture(corrupt)
	if err != nil {
		t.Fatalf("wrong declaration must remain well-formed: %v", err)
	}
	if err := validateFixtureModel(fixture); err == nil || !strings.Contains(err.Error(), "model declaration mismatch") {
		t.Fatalf("independent model did not reject the corrupted expected state: %v", err)
	}
}

func TestStrictMalformedFixtureInputs(t *testing.T) {
	base := string(mustFixture(t))
	cases := []struct {
		name        string
		needle      string
		replacement string
	}{
		{"wrong schema", fixtureSchema, "wrong.schema"},
		{"boolean address", `"block": 1`, `"block": true`},
		{"fractional geometry", `"physical_pages": 6`, `"physical_pages": 6.0`},
		{"nonportable integer", `"physical_pages": 6`, `"physical_pages": 9007199254740992`},
		{"null status list", `"factory_bad": [
        1
      ]`, `"factory_bad": null`},
		{"unknown status", `
              "factory_bad",
              "available"`, `
              "mystery",
              "available"`},
		{"missing field", `"reserved_pages": 0`, `"reserved": 0`},
		{"duplicate member", `"op": "status"`, `"op": "status", "op": "status"`},
		{"trailing value", `"description": "Factory defects and in-service retirement monotonically exclude physical blocks from allocation."`, `"description": "Factory defects and in-service retirement monotonically exclude physical blocks from allocation."} {}`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if !strings.Contains(base, tc.needle) {
				t.Fatalf("fixture mutation anchor missing: %q", tc.needle)
			}
			mutated := strings.Replace(base, tc.needle, tc.replacement, 1)
			if _, err := parseFixture([]byte(mutated)); err == nil {
				t.Fatalf("malformed mutation %q was accepted", tc.name)
			}
		})
	}
	if _, err := parseFixture(bytes.Repeat([]byte{' '}, fixtureLimit+1)); err == nil {
		t.Fatal("oversized fixture was accepted")
	}
	if _, err := parseFixture([]byte{'{', '"', 0xff, '"', ':', '1', '}'}); err == nil {
		t.Fatal("invalid UTF-8 fixture was accepted")
	}
	deep := []byte(strings.Repeat("[", fixtureDepth+2) + "0" + strings.Repeat("]", fixtureDepth+2))
	if _, err := parseFixture(deep); err == nil {
		t.Fatal("excessively nested fixture was accepted")
	}
}

func FuzzParseAllocationRetirementFixture(f *testing.F) {
	f.Add(mustFixture(f))
	f.Add([]byte(`{"schema":"nope"}`))
	f.Fuzz(func(t *testing.T, raw []byte) {
		fixture, err := parseFixture(raw)
		if err != nil {
			return
		}
		if err := validateFixtureModel(fixture); err != nil {
			return
		}
		if err := replayFixture(fixture); err != nil {
			t.Fatalf("model-accepted fixture disagrees with runtime: %v", err)
		}
	})
}

func mustFixture(t testing.TB) []byte {
	t.Helper()
	path := filepath.Join("..", "..", "..", "..", "code", "specs", "fixtures", "database-media-v1", "ftl-allocation-retirement.json")
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read canonical allocation-retirement fixture: %v", err)
	}
	return raw
}

func parseFixture(raw []byte) (retirementFixture, error) {
	if len(raw) == 0 || len(raw) > fixtureLimit {
		return retirementFixture{}, fmt.Errorf("fixture byte limit exceeded")
	}
	if !utf8.Valid(raw) {
		return retirementFixture{}, fmt.Errorf("fixture is not valid UTF-8")
	}
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	nodes := 0
	value, err := parseJSONValue(decoder, 0, &nodes)
	if err != nil {
		return retirementFixture{}, err
	}
	if _, err := decoder.Token(); !errors.Is(err, io.EOF) {
		return retirementFixture{}, fmt.Errorf("fixture has trailing JSON value")
	}
	root, err := fixtureObject(value, "schema", "description", "cases")
	if err != nil {
		return retirementFixture{}, err
	}
	schema, err := fixtureString(root["schema"])
	if err != nil || schema != fixtureSchema {
		return retirementFixture{}, fmt.Errorf("unexpected fixture schema")
	}
	description, err := fixtureString(root["description"])
	if err != nil || strings.TrimSpace(description) == "" {
		return retirementFixture{}, fmt.Errorf("fixture description must be nonempty text")
	}
	caseValues, ok := root["cases"].([]any)
	if !ok || len(caseValues) == 0 {
		return retirementFixture{}, fmt.Errorf("fixture cases must be a nonempty array")
	}
	result := retirementFixture{cases: make([]retirementFixtureCase, 0, len(caseValues))}
	seenNames := map[string]bool{}
	for caseIndex, caseValue := range caseValues {
		object, err := fixtureObject(caseValue, "name", "physical_pages", "pages_per_block", "factory_bad", "steps")
		if err != nil {
			return retirementFixture{}, fmt.Errorf("case %d: %w", caseIndex, err)
		}
		name, err := fixtureString(object["name"])
		if err != nil || strings.TrimSpace(name) == "" || seenNames[name] {
			return retirementFixture{}, fmt.Errorf("case %d has empty or duplicate name", caseIndex)
		}
		seenNames[name] = true
		physicalPages, err := fixtureInteger(object["physical_pages"])
		if err != nil {
			return retirementFixture{}, fmt.Errorf("case %s physical_pages: %w", name, err)
		}
		pagesPerBlock, err := fixtureInteger(object["pages_per_block"])
		if err != nil {
			return retirementFixture{}, fmt.Errorf("case %s pages_per_block: %w", name, err)
		}
		badValues, ok := object["factory_bad"].([]any)
		if !ok {
			return retirementFixture{}, fmt.Errorf("case %s factory_bad must be an integer array", name)
		}
		badBlocks := make([]int64, len(badValues))
		for index, item := range badValues {
			badBlocks[index], err = fixtureInteger(item)
			if err != nil {
				return retirementFixture{}, fmt.Errorf("case %s factory_bad[%d]: %w", name, index, err)
			}
		}
		stepValues, ok := object["steps"].([]any)
		if !ok || len(stepValues) == 0 {
			return retirementFixture{}, fmt.Errorf("case %s steps must be a nonempty array", name)
		}
		parsed := retirementFixtureCase{name: name, physicalPages: physicalPages, pagesPerBlock: pagesPerBlock, factoryBad: badBlocks}
		for stepIndex, stepValue := range stepValues {
			step, err := parseFixtureStep(stepValue)
			if err != nil {
				return retirementFixture{}, fmt.Errorf("case %s step %d: %w", name, stepIndex, err)
			}
			parsed.steps = append(parsed.steps, step)
		}
		result.cases = append(result.cases, parsed)
	}
	return result, nil
}

func parseFixtureStep(value any) (retirementFixtureStep, error) {
	stepObject, err := fixtureObject(value, "command", "expected")
	if err != nil {
		return retirementFixtureStep{}, err
	}
	commandObject, ok := stepObject["command"].(map[string]any)
	if !ok {
		return retirementFixtureStep{}, fmt.Errorf("command must be an object")
	}
	operation, err := fixtureString(commandObject["op"])
	if err != nil {
		return retirementFixtureStep{}, fmt.Errorf("command op must be text")
	}
	step := retirementFixtureStep{operation: operation}
	switch operation {
	case "status", "begin_retirement":
		if err := exactObjectKeys(commandObject, "op", "block"); err != nil {
			return step, err
		}
		block, err := fixtureInteger(commandObject["block"])
		if err != nil {
			return step, fmt.Errorf("command block: %w", err)
		}
		step.block = &block
	case "complete_retirement":
		if err := exactObjectKeys(commandObject, "op", "block", "occupancy"); err != nil {
			return step, err
		}
		block, err := fixtureInteger(commandObject["block"])
		if err != nil {
			return step, fmt.Errorf("command block: %w", err)
		}
		step.block = &block
		occupancyObject, err := fixtureObject(commandObject["occupancy"], "live_pages", "reserved_pages")
		if err != nil {
			return step, fmt.Errorf("command occupancy: %w", err)
		}
		live, err := fixtureInteger(occupancyObject["live_pages"])
		if err != nil {
			return step, fmt.Errorf("live_pages: %w", err)
		}
		reserved, err := fixtureInteger(occupancyObject["reserved_pages"])
		if err != nil {
			return step, fmt.Errorf("reserved_pages: %w", err)
		}
		step.occupancy = &Occupancy{LivePages: live, ReservedPages: reserved}
	case "excluded_pages":
		if err := exactObjectKeys(commandObject, "op"); err != nil {
			return step, err
		}
	default:
		return step, fmt.Errorf("unknown command operation %q", operation)
	}

	expected, err := fixtureObject(stepObject["expected"], "error", "status", "statuses", "excluded_pages")
	if err != nil {
		return step, fmt.Errorf("expected: %w", err)
	}
	if expected["error"] != nil {
		step.wantError, err = fixtureString(expected["error"])
		if err != nil || !knownErrorName(step.wantError) {
			return step, fmt.Errorf("expected error is unknown or not text")
		}
	}
	if expected["status"] != nil {
		status, err := fixtureString(expected["status"])
		if err != nil || !knownStatusName(status) {
			return step, fmt.Errorf("expected status is unknown or not text")
		}
		step.wantStatus = &status
	}
	if (operation == "status") != (step.wantStatus != nil) {
		return step, fmt.Errorf("expected status must be present only for status commands")
	}
	statusValues, ok := expected["statuses"].([]any)
	if !ok {
		return step, fmt.Errorf("expected statuses must be an array")
	}
	for _, item := range statusValues {
		status, err := fixtureString(item)
		if err != nil || !knownStatusName(status) {
			return step, fmt.Errorf("expected statuses contains invalid value")
		}
		step.wantStates = append(step.wantStates, status)
	}
	maskValues, ok := expected["excluded_pages"].([]any)
	if !ok {
		return step, fmt.Errorf("expected excluded_pages must be a boolean array")
	}
	for _, item := range maskValues {
		value, ok := item.(bool)
		if !ok {
			return step, fmt.Errorf("expected excluded_pages contains non-boolean")
		}
		step.wantMask = append(step.wantMask, value)
	}
	return step, nil
}

func validateFixtureModel(fixture retirementFixture) error {
	for _, testCase := range fixture.cases {
		model, err := newModel(testCase.physicalPages, testCase.pagesPerBlock, testCase.factoryBad)
		if err != nil {
			return fmt.Errorf("case %s model geometry: %w", testCase.name, err)
		}
		blockCount := len(model.statuses)
		for index, step := range testCase.steps {
			state, status, errorCode, err := modelFixtureCommand(model, step)
			if err != nil {
				return fmt.Errorf("case %s step %d: %w", testCase.name, index, err)
			}
			if errorCode != step.wantError || status != pointerValue(step.wantStatus) ||
				!reflect.DeepEqual(state.statusNames(), step.wantStates) ||
				!equalBools(state.excludedPages(), step.wantMask) {
				return fmt.Errorf("case %s step %d model declaration mismatch: error=%q status=%q states=%v mask=%v", testCase.name, index, errorCode, status, state.statusNames(), state.excludedPages())
			}
			if len(step.wantStates) != blockCount || len(step.wantMask) != int(testCase.physicalPages) {
				return fmt.Errorf("case %s step %d expected state or mask has wrong length", testCase.name, index)
			}
			model = state
		}
	}
	return nil
}

func newModel(physicalPages, pagesPerBlock int64, factoryBad []int64) (modelLedger, error) {
	if physicalPages < 2 || physicalPages > 128 || pagesPerBlock < 1 || pagesPerBlock > physicalPages || physicalPages%pagesPerBlock != 0 {
		return modelLedger{}, fmt.Errorf("geometry")
	}
	blocks := physicalPages / pagesPerBlock
	if int64(len(factoryBad)) > blocks {
		return modelLedger{}, fmt.Errorf("bad list too long")
	}
	model := modelLedger{pagesPerBlock: pagesPerBlock, statuses: make([]modelStatus, int(blocks))}
	previous := int64(-1)
	for index, block := range factoryBad {
		if block < 0 || block >= blocks {
			return modelLedger{}, fmt.Errorf("factory block out of bounds")
		}
		if index > 0 && block <= previous {
			return modelLedger{}, fmt.Errorf("factory blocks not strictly increasing")
		}
		model.statuses[int(block)] = modelFactoryBad
		previous = block
	}
	return model, nil
}

func modelFixtureCommand(model modelLedger, step retirementFixtureStep) (modelLedger, string, string, error) {
	switch step.operation {
	case "excluded_pages":
		return model, "", "", nil
	case "status":
		if step.block == nil || *step.block < 0 || *step.block >= int64(len(model.statuses)) {
			return model, "", "block", nil
		}
		return model, model.statusNames()[int(*step.block)], "", nil
	case "begin_retirement":
		if step.block == nil {
			return model, "", "", fmt.Errorf("missing block")
		}
		next, code := applyModel(model, modelCommand{kind: "begin", block: *step.block})
		return next, "", code, nil
	case "complete_retirement":
		if step.block == nil || step.occupancy == nil {
			return model, "", "", fmt.Errorf("missing completion arguments")
		}
		next, code := applyModel(model, modelCommand{kind: "complete", block: *step.block, occupancy: *step.occupancy})
		return next, "", code, nil
	default:
		return model, "", "", fmt.Errorf("unsupported fixture operation")
	}
}

func replayFixture(fixture retirementFixture) error {
	for _, testCase := range fixture.cases {
		ledger, err := New(testCase.physicalPages, testCase.pagesPerBlock, testCase.factoryBad)
		if err != nil {
			return fmt.Errorf("case %s runtime construction: %w", testCase.name, err)
		}
		for index, step := range testCase.steps {
			predecessor := ledger
			var gotError error
			var gotStatus *Status
			switch step.operation {
			case "status":
				status, statusErr := ledger.Status(*step.block)
				gotError = statusErr
				if statusErr == nil {
					gotStatus = &status
				}
			case "begin_retirement":
				ledger, gotError = ledger.BeginRetirement(*step.block)
			case "complete_retirement":
				ledger, gotError = ledger.CompleteRetirement(*step.block, *step.occupancy)
			case "excluded_pages":
				_, gotError = ledger.ExcludedPages()
			}
			if errorName(gotError) != step.wantError {
				return fmt.Errorf("case %s step %d runtime error %q, expected %q", testCase.name, index, errorName(gotError), step.wantError)
			}
			if step.operation == "status" && gotError == nil && (gotStatus == nil || gotStatus.String() != pointerValue(step.wantStatus)) {
				return fmt.Errorf("case %s step %d runtime status mismatch", testCase.name, index)
			}
			if gotError != nil && !reflect.DeepEqual(ledger, predecessor) {
				return fmt.Errorf("case %s step %d refusal mutated its predecessor", testCase.name, index)
			}
			states, mask, observeErr := observeLedger(ledger)
			if observeErr != nil || !reflect.DeepEqual(states, step.wantStates) || !equalBools(mask, step.wantMask) {
				return fmt.Errorf("case %s step %d runtime observation differs: states=%v mask=%v err=%v", testCase.name, index, states, mask, observeErr)
			}
		}
	}
	return nil
}

func observeLedger(ledger Ledger) ([]string, []bool, error) {
	states := make([]string, len(ledger.blocks))
	for block := range states {
		status, err := ledger.Status(int64(block))
		if err != nil {
			return nil, nil, err
		}
		states[block] = status.String()
	}
	mask, err := ledger.ExcludedPages()
	return states, mask, err
}

func pointerValue(value *string) string {
	if value == nil {
		return ""
	}
	return *value
}

func knownStatusName(value string) bool {
	switch value {
	case "available", "factory_bad", "draining", "retired":
		return true
	default:
		return false
	}
}

func knownErrorName(value string) bool {
	switch value {
	case "block", "factory_bad", "occupancy", "not_draining", "block_occupied":
		return true
	default:
		return false
	}
}

func fixtureObject(value any, keys ...string) (map[string]any, error) {
	object, ok := value.(map[string]any)
	if !ok {
		return nil, fmt.Errorf("expected object")
	}
	if err := exactObjectKeys(object, keys...); err != nil {
		return nil, err
	}
	return object, nil
}

func exactObjectKeys(object map[string]any, keys ...string) error {
	if len(object) != len(keys) {
		return fmt.Errorf("object has missing or unknown fields")
	}
	for _, key := range keys {
		if _, ok := object[key]; !ok {
			return fmt.Errorf("object is missing field %q", key)
		}
	}
	return nil
}

func fixtureString(value any) (string, error) {
	stringValue, ok := value.(string)
	if !ok {
		return "", fmt.Errorf("expected string")
	}
	return stringValue, nil
}

func fixtureInteger(value any) (int64, error) {
	number, ok := value.(json.Number)
	if !ok {
		return 0, fmt.Errorf("expected exact JSON integer")
	}
	parsed, err := number.Int64()
	if err != nil || parsed < -maxSafeInt || parsed > maxSafeInt {
		return 0, fmt.Errorf("integer outside portable range")
	}
	return parsed, nil
}

func parseJSONValue(decoder *json.Decoder, depth int, nodes *int) (any, error) {
	if depth > fixtureDepth {
		return nil, fmt.Errorf("fixture nesting limit exceeded")
	}
	*nodes++
	if *nodes > fixtureNodes {
		return nil, fmt.Errorf("fixture node limit exceeded")
	}
	token, err := decoder.Token()
	if err != nil {
		return nil, fmt.Errorf("invalid JSON token: %w", err)
	}
	delimiter, isDelimiter := token.(json.Delim)
	if !isDelimiter {
		return token, nil
	}
	switch delimiter {
	case '{':
		object := make(map[string]any)
		for decoder.More() {
			keyToken, err := decoder.Token()
			if err != nil {
				return nil, fmt.Errorf("invalid object key: %w", err)
			}
			key, ok := keyToken.(string)
			if !ok {
				return nil, fmt.Errorf("object key is not text")
			}
			if _, duplicate := object[key]; duplicate {
				return nil, fmt.Errorf("duplicate object key %q", key)
			}
			value, err := parseJSONValue(decoder, depth+1, nodes)
			if err != nil {
				return nil, err
			}
			object[key] = value
		}
		end, err := decoder.Token()
		if err != nil || end != json.Delim('}') {
			return nil, fmt.Errorf("unterminated object")
		}
		return object, nil
	case '[':
		values := make([]any, 0)
		for decoder.More() {
			value, err := parseJSONValue(decoder, depth+1, nodes)
			if err != nil {
				return nil, err
			}
			values = append(values, value)
		}
		end, err := decoder.Token()
		if err != nil || end != json.Delim(']') {
			return nil, fmt.Errorf("unterminated array")
		}
		return values, nil
	default:
		return nil, fmt.Errorf("unexpected JSON delimiter")
	}
}

type rawFactoryCase struct {
	Blocks        int   `json:"blocks"`
	PagesPerBlock int   `json:"pages_per_block"`
	BadBlocks     []int `json:"bad_blocks"`
}

func readFactoryProfileCase(t testing.TB) (rawFactoryCase, error) {
	t.Helper()
	path := filepath.Join("..", "..", "..", "..", "code", "specs", "fixtures", "database-media-v1", "nand-factory-bad-blocks.json")
	raw, err := os.ReadFile(path)
	if err != nil {
		return rawFactoryCase{}, err
	}
	var document struct {
		Schema string           `json:"schema"`
		Cases  []rawFactoryCase `json:"cases"`
	}
	if err := json.Unmarshal(raw, &document); err != nil {
		return rawFactoryCase{}, err
	}
	if document.Schema != "coding-adventures.database-media.nand-factory-bad-blocks.v1" || len(document.Cases) == 0 {
		return rawFactoryCase{}, fmt.Errorf("canonical factory profile fixture changed shape")
	}
	return document.Cases[0], nil
}
