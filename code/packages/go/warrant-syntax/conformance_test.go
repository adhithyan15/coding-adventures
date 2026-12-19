package warrantsyntax

// ─────────────────────────────────────────────────────────────────────────────
// Differential conformance against the reference reader (VER04z §4)
//
// code/specs/fixtures/warrant-layout-v1 holds frozen inputs and, in
// expected.json, what the Rust reader says about each one. This test asks the
// Go reader the same questions and compares every field: the error's stage,
// kind and byte range, or every token's kind, text, normalized span and
// original span.
//
// The test reads files from the repository, like other packages' conformance
// tests. The package itself reads nothing.
// ─────────────────────────────────────────────────────────────────────────────

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"testing"
)

const fixtureDir = "../../../specs/fixtures/warrant-layout-v1"

type fixtureError struct {
	Stage string `json:"stage"`
	Kind  string `json:"kind"`
	Range []int  `json:"range"`
}

type fixtureCase struct {
	Input  string            `json:"input"`
	SHA256 string            `json:"sha256"`
	Error  *fixtureError     `json:"error"`
	Tokens []json.RawMessage `json:"tokens"`
}

type fixtureFile struct {
	Format string        `json:"format"`
	Cases  []fixtureCase `json:"cases"`
}

func loadFixtures(t *testing.T) fixtureFile {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(fixtureDir, "expected.json"))
	if err != nil {
		t.Fatalf("read expected.json: %v", err)
	}
	dec := json.NewDecoder(bytes.NewReader(data))
	dec.DisallowUnknownFields()
	var f fixtureFile
	if err := dec.Decode(&f); err != nil {
		t.Fatalf("decode expected.json: %v", err)
	}
	if f.Format != "warrant-layout-v1" {
		t.Fatalf("format = %q, want warrant-layout-v1", f.Format)
	}
	return f
}

// goAnswer runs both stages and renders the outcome in the fixture's shape,
// so comparison is a plain equality check.
func goAnswer(src []byte) (*fixtureError, []string) {
	doc, err := Admit(src, DefaultSourceLimits())
	if err != nil {
		se := err.(*SourceError)
		return &fixtureError{Stage: "source", Kind: se.Kind.String(), Range: rangeSlice(se.Range)}, nil
	}
	tokens, err := CaptureLayout(doc, DefaultLayoutLimits())
	if err != nil {
		le := err.(*LayoutError)
		return &fixtureError{Stage: "layout", Kind: le.Kind.String(), Range: rangeSlice(le.Range)}, nil
	}
	rows := make([]string, 0, len(tokens))
	for _, tok := range tokens {
		span, ok := tok.OriginalSpan(doc)
		if !ok {
			return &fixtureError{Stage: "go", Kind: "UnmappableSpan"}, nil
		}
		text, _ := json.Marshal(tok.Text)
		rows = append(rows, fmt.Sprintf("[%q,%s,%d,%d,%d,%d,%d,%d,%d,%d]",
			tok.Kind.String(), text, tok.Start, tok.End,
			span.Start.ByteOffset, span.Start.Line, span.Start.ByteColumn,
			span.End.ByteOffset, span.End.Line, span.End.ByteColumn))
	}
	return nil, rows
}

func rangeSlice(r *ByteRange) []int {
	if r == nil {
		return nil
	}
	return []int{r.Start, r.End}
}

// canonicalRow re-encodes one fixture token row so that formatting
// differences in the JSON (such as escapes) cannot cause a false mismatch.
func canonicalRow(t *testing.T, raw json.RawMessage) string {
	t.Helper()
	var row []any
	if err := json.Unmarshal(raw, &row); err != nil || len(row) != 10 {
		t.Fatalf("malformed token row %s", raw)
	}
	kind, _ := row[0].(string)
	text, _ := json.Marshal(row[1])
	nums := make([]int, 8)
	for i := range nums {
		f, ok := row[i+2].(float64)
		if !ok {
			t.Fatalf("malformed token row %s", raw)
		}
		nums[i] = int(f)
	}
	return fmt.Sprintf("[%q,%s,%d,%d,%d,%d,%d,%d,%d,%d]", kind, text,
		nums[0], nums[1], nums[2], nums[3], nums[4], nums[5], nums[6], nums[7])
}

func TestConformanceWithReferenceReader(t *testing.T) {
	f := loadFixtures(t)
	if len(f.Cases) < 100 {
		t.Fatalf("only %d cases; the fixture set should not shrink silently", len(f.Cases))
	}

	// Every input file has exactly one expected answer, and vice versa.
	entries, err := os.ReadDir(filepath.Join(fixtureDir, "inputs"))
	if err != nil {
		t.Fatal(err)
	}
	var onDisk, listed []string
	for _, e := range entries {
		onDisk = append(onDisk, e.Name())
	}
	for _, c := range f.Cases {
		listed = append(listed, c.Input)
	}
	sort.Strings(onDisk)
	if fmt.Sprint(onDisk) != fmt.Sprint(listed) {
		t.Fatalf("inputs on disk and in expected.json differ:\n disk %v\n json %v", onDisk, listed)
	}

	errorsSeen, tokensSeen := 0, 0
	for _, c := range f.Cases {
		t.Run(c.Input, func(t *testing.T) {
			src, err := os.ReadFile(filepath.Join(fixtureDir, "inputs", c.Input))
			if err != nil {
				t.Fatal(err)
			}
			sum := sha256.Sum256(src)
			if got := hex.EncodeToString(sum[:]); got != c.SHA256 {
				t.Fatalf("input bytes changed (sha256 %s, expected.json has %s); regenerate with code/programs/rust/warrant-layout-dump", got, c.SHA256)
			}
			gotErr, gotRows := goAnswer(src)
			if c.Error != nil {
				errorsSeen++
				if gotErr == nil {
					t.Fatalf("Rust refuses (%s %s %v); Go accepted with %d tokens", c.Error.Stage, c.Error.Kind, c.Error.Range, len(gotRows))
				}
				if gotErr.Stage != c.Error.Stage || gotErr.Kind != c.Error.Kind || fmt.Sprint(gotErr.Range) != fmt.Sprint(c.Error.Range) {
					t.Fatalf("Rust refuses %+v; Go refuses %+v", *c.Error, *gotErr)
				}
				return
			}
			tokensSeen++
			if gotErr != nil {
				t.Fatalf("Rust accepts; Go refuses %+v", *gotErr)
			}
			if len(gotRows) != len(c.Tokens) {
				t.Errorf("token count: Rust %d, Go %d", len(c.Tokens), len(gotRows))
			}
			for i := 0; i < len(gotRows) && i < len(c.Tokens); i++ {
				if want := canonicalRow(t, c.Tokens[i]); gotRows[i] != want {
					t.Fatalf("token %d differs:\n rust %s\n go   %s", i, want, gotRows[i])
				}
			}
		})
	}
	// Both outcomes must be exercised, or the comparison proves little.
	if errorsSeen < 10 || tokensSeen < 50 {
		t.Fatalf("coverage too thin: %d refusals, %d accepted inputs", errorsSeen, tokensSeen)
	}
}
