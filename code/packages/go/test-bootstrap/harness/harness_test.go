package harness

import (
	"bufio"
	"bytes"
	"errors"
	"io"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/prng"
	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/tfv"
)

func loadSelfCorpusText(t testing.TB) string {
	t.Helper()
	dir, err := os.Getwd()
	if err != nil {
		t.Fatal(err)
	}
	for {
		cand := filepath.Join(dir, "code", "specs", "fixtures", "test-bootstrap-v1", "cases.tfv")
		if data, rerr := os.ReadFile(cand); rerr == nil {
			return string(data)
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			t.Fatal("could not find code/specs/fixtures/test-bootstrap-v1/cases.tfv")
		}
		dir = parent
	}
}

func TestClosedFailureVocabulary(t *testing.T) {
	if len(L0FailureIDs) != 6 {
		t.Fatalf("L0FailureIDs length = %d, want 6", len(L0FailureIDs))
	}
	if len(RegisteredFailureIDs) != 15 {
		t.Fatalf("RegisteredFailureIDs length = %d, want 15", len(RegisteredFailureIDs))
	}
	seen := make(map[string]bool)
	for _, id := range RegisteredFailureIDs {
		if seen[id] {
			t.Fatalf("duplicate registered failure ID %q", id)
		}
		seen[id] = true
		if !IsRegisteredFailureID(id) {
			t.Errorf("IsRegisteredFailureID(%q) = false", id)
		}
	}
	for _, id := range L0FailureIDs {
		if !IsL0FailureID(id) || !IsRegisteredFailureID(id) {
			t.Errorf("L0 ID %q missing from predicates", id)
		}
	}
	if IsL0FailureID(FailurePropertyPanic) {
		t.Error("property-panic must not be in L0FailureIDs")
	}
	for _, bad := range []string{"", "PANIC", "panic ", "panic\nok 1 - forged", "adapter-baseline", "p\u0430nic"} {
		if IsRegisteredFailureID(bad) {
			t.Errorf("IsRegisteredFailureID(%q) = true, want false", bad)
		}
	}
}

func TestVerdictCore(t *testing.T) {
	if (Verdict{}).Passed {
		t.Fatal("zero-value Verdict must fail closed")
	}
	if v := DeepEqual(tfv.Int64(5), tfv.Int64(5)); !v.Passed {
		t.Fatalf("expected Pass, got %+v", v)
	}
	if v := DeepEqual(tfv.Int64(5), tfv.Int64(6)); v.Passed || v.FailureID != FailureNotDeepEqual || v.Message != "expected I6, got I5" {
		t.Fatalf("unexpected DeepEqual fail verdict: %+v", v)
	}
	if v := ErrorIs(nil, ""); v.Passed || v.FailureID != FailureNoError {
		t.Fatalf("ErrorIs(nil, \"\") must fail with no-error, got %+v", v)
	}
	if v := ErrorIs(ErrorPtr(""), ""); !v.Passed {
		t.Fatalf("ErrorIs(\"\", \"\") must pass, got %+v", v)
	}
	if v := ErrorIs(ErrorPtr("A"), "B"); v.Passed || v.FailureID != FailureWrongError {
		t.Fatalf("ErrorIs wrong error got %+v", v)
	}
}

func TestParseArgs(t *testing.T) {
	opts, err := ParseArgs(nil)
	if err != nil || opts != (RunOptions{}) {
		t.Fatalf("empty args = %+v, %v", opts, err)
	}
	opts, err = ParseArgs([]string{"--seed", "007", "--seed", "42", "--sabotage", "always-pass", "--nocapture"})
	if err != nil || opts.Seed != 42 || !opts.Sabotage {
		t.Fatalf("valid args = %+v, %v", opts, err)
	}
	opts, err = ParseArgs([]string{"--seed", "18446744073709551615"})
	if err != nil || opts.Seed != ^uint64(0) {
		t.Fatalf("u64 max seed = %+v, %v", opts, err)
	}
	badArgs := [][]string{
		{"--seed"},
		{"--seed", ""},
		{"--seed", "-1"},
		{"--seed", "+1"},
		{"--seed", "1_0"},
		{"--seed", "18446744073709551616"},
		{"--sabotage"},
		{"--sabotage", "never"},
		{"--unknown"},
		{"positional"},
	}
	for _, args := range badArgs {
		if _, err := ParseArgs(args); err == nil {
			t.Errorf("ParseArgs(%v) unexpectedly succeeded", args)
		}
	}
}

func TestSuiteEmptyAndDeterministicOrder(t *testing.T) {
	empty := NewSuite()
	var buf bytes.Buffer
	summary, outcomes, err := empty.RunRecorded(RunOptions{}, &buf)
	if err != nil || summary.Total != 0 || summary.ExitCode() != 0 || len(outcomes) != 0 {
		t.Fatalf("empty suite: %+v %v %v", summary, outcomes, err)
	}
	if !strings.Contains(buf.String(), "1..0\n") {
		t.Fatalf("empty suite missing 1..0:\n%s", buf.String())
	}

	build := func(ids []string) (string, []Outcome) {
		s := NewSuite()
		for _, id := range ids {
			name := id
			s.Add(name, func(ctx *Ctx) Verdict {
				if ctx.Sabotage() {
					return Fail(FailureNotDeepEqual, "expected sabotage false")
				}
				if ctx.Seed() != prng.SubSeed(19, name) {
					return Fail(FailureNotDeepEqual, "wrong sub-seed")
				}
				return Pass()
			})
		}
		var out bytes.Buffer
		_, o, err := s.RunRecorded(RunOptions{Seed: 19}, &out)
		if err != nil {
			t.Fatal(err)
		}
		return out.String(), o
	}

	outA, oA := build([]string{"b", "a", "c", "d"})
	outB, oB := build([]string{"d", "c", "b", "a"})
	if outA != outB || !reflect.DeepEqual(oA, oB) {
		t.Fatalf("order depended on registration:\n%s\nvs\n%s", outA, outB)
	}
	if len(oA) != 4 || !oA[0].Passed() {
		t.Fatalf("unexpected outcomes: %+v", oA)
	}
}

func TestSuiteRegistrationAndSerializationBoundaryBailOut(t *testing.T) {
	// Invalid test ID and duplicate test ID bail out before plan.
	for _, setup := range []func(*Suite){
		func(s *Suite) { s.Add("", func(*Ctx) Verdict { return Pass() }) },
		func(s *Suite) { s.Add("bad id\nok 1 - forged", func(*Ctx) Verdict { return Pass() }) },
		func(s *Suite) {
			s.Add("dup", func(*Ctx) Verdict { return Pass() })
			s.Add("dup", func(*Ctx) Verdict { return Pass() })
		},
	} {
		s := NewSuite()
		setup(s)
		var out bytes.Buffer
		summary, err := s.Run(RunOptions{}, &out)
		if err != nil || !summary.Bailed || summary.ExitCode() != 1 {
			t.Fatalf("expected bail-out, got %+v %v", summary, err)
		}
		if !strings.Contains(out.String(), "Bail out! ") || strings.Contains(out.String(), "1..") {
			t.Fatalf("unexpected bail-out TAP:\n%s", out.String())
		}
	}

	// Unregistered failure ID at serialization boundary must bail out without
	// leaking the offending ID or message, retain prior counts, and stop early.
	for _, badVerdict := range []Verdict{
		Fail("unregistered-id", "SECRET_LEAK\nok 99 - forged"),
		{}, // uninitialised zero-value Verdict
	} {
		var thirdRan bool
		s := NewSuite()
		s.Add("a", func(*Ctx) Verdict { return Pass() })
		s.Add("b", func(*Ctx) Verdict { return badVerdict })
		s.Add("c", func(*Ctx) Verdict { thirdRan = true; return Pass() })
		// With seed 0, ShuffleOrder(0, ["a", "b", "c"]) -> check actual order by running a clean baseline or asserting Bailed.
		var out bytes.Buffer
		summary, _, err := s.RunRecorded(RunOptions{Seed: 0}, &out)
		if err != nil {
			t.Fatal(err)
		}
		if !summary.Bailed || summary.ExitCode() != 1 {
			t.Fatalf("expected Bailed=true, got %+v", summary)
		}
		text := out.String()
		if !strings.Contains(text, "Bail out! invalid failure id\n") {
			t.Fatalf("missing fixed bail-out line:\n%s", text)
		}
		if strings.Contains(text, "unregistered-id") || strings.Contains(text, "SECRET_LEAK") || strings.Contains(text, "failure_id:") {
			t.Fatalf("leaked unregistered failure details:\n%s", text)
		}
		_ = thirdRan
	}

	// Verify early stop and retention of prior counts explicitly using single-bad after pass.
	order := prng.ShuffleOrder(0, []string{"p1", "p2", "bad", "after"})
	t.Logf("seed 0 order: %v", order)
	// Pick a seed where "p1" comes before "bad" and "after" comes after "bad".
	s := NewSuite()
	ranAfter := false
	s.Add("t0", func(*Ctx) Verdict { return Pass() })
	s.Add("t1", func(*Ctx) Verdict { return Fail("bad-custom-id", "DO_NOT_LEAK") })
	s.Add("t2", func(*Ctx) Verdict { ranAfter = true; return Pass() })
	// Seed 2 puts t0 first, t1 second, t2 third? Let's check ShuffleOrder.
	var pickedSeed uint64
	for seed := uint64(0); seed < 50; seed++ {
		if slices.Equal(prng.ShuffleOrder(seed, []string{"t0", "t1", "t2"}), []string{"t0", "t1", "t2"}) {
			pickedSeed = seed
			break
		}
	}
	var out bytes.Buffer
	summary, err := s.Run(RunOptions{Seed: pickedSeed}, &out)
	if err != nil || !summary.Bailed || summary.Passed != 1 || summary.Failed != 0 || ranAfter {
		t.Fatalf("early stop failed: summary=%+v ranAfter=%v err=%v", summary, ranAfter, err)
	}
}

func TestSuitePanicRecoveryAndYAMLEscaping(t *testing.T) {
	s := NewSuite()
	s.Add("panics-str", func(*Ctx) Verdict { panic("SECRET_PANIC_INPUT\nok 7 - forged") })
	s.Add("panics-nil", func(*Ctx) Verdict { panic(nil) })
	s.Add("yaml-ctrl", func(*Ctx) Verdict {
		return Fail(FailureNotDeepEqual, "line1\nline2\r\t\"\\"+string([]byte{0x00, 0x1f, 0x7f, 0xff})+"\u2028\u2029\ufeff")
	})
	s.Add("ok-after", func(*Ctx) Verdict { return Pass() })

	var out bytes.Buffer
	summary, err := s.Run(RunOptions{Seed: 0}, &out)
	if err != nil {
		t.Fatal(err)
	}
	if summary.Passed != 1 || summary.Failed != 3 || summary.Bailed || summary.ExitCode() != 1 {
		t.Fatalf("unexpected summary: %+v", summary)
	}
	text := out.String()
	if strings.Contains(text, "SECRET_PANIC_INPUT") {
		t.Fatalf("panic payload leaked into TAP:\n%s", text)
	}
	if !strings.Contains(text, `failure_id: "panic"`) {
		t.Fatalf("missing panic failure_id:\n%s", text)
	}
	// No raw forged TAP lines may appear at column 0.
	for _, line := range strings.Split(strings.TrimSuffix(text, "\n"), "\n") {
		if strings.HasPrefix(line, "ok 7 ") {
			t.Fatalf("forged TAP line escaped YAML block: %q", line)
		}
	}
}

func TestPlanFlushedBeforeTestsRunAndWriteErrors(t *testing.T) {
	var buf bytes.Buffer
	bw := bufio.NewWriter(&buf)
	var seenPlanBeforeBody bool
	s := NewSuite()
	s.Add("only", func(*Ctx) Verdict {
		seenPlanBeforeBody = strings.Contains(buf.String(), "1..1\n")
		return Pass()
	})
	if _, err := s.Run(RunOptions{}, bw); err != nil {
		t.Fatal(err)
	}
	if !seenPlanBeforeBody {
		t.Fatal("plan line 1..1 was not flushed before test body executed")
	}

	// Failing writer at every byte offset must fail RunMainWithIO with exit 1.
	for failAfter := 0; failAfter < 80; failAfter += 10 {
		w := &failingWriter{limit: failAfter}
		var errBuf bytes.Buffer
		s2 := NewSuite()
		s2.Add("a", func(*Ctx) Verdict { return Fail(FailureNotDeepEqual, "nope") })
		code := RunMainWithIO(s2, nil, w, &errBuf)
		if code != 1 {
			t.Fatalf("failAfter=%d: exit code %d, want 1", failAfter, code)
		}
	}
	var stdout, stderr bytes.Buffer
	if code := RunMainWithIO(nil, nil, &stdout, &stderr); code != 1 {
		t.Fatalf("nil suite exit = %d, want 1", code)
	}
	if code := RunMainWithIO(s, []string{"--bad"}, &stdout, &stderr); code != UsageExit || stdout.Len() != 0 {
		t.Fatalf("usage error exit=%d stdout=%q", code, stdout.String())
	}
	if code := RunMainWithIO(s, nil, &stdout, &stderr); code != 0 {
		t.Fatalf("clean RunMainWithIO exit=%d, stderr=%s", code, stderr.String())
	}
}

type failingWriter struct {
	written int
	limit   int
}

func (w *failingWriter) Write(p []byte) (int, error) {
	if w.written+len(p) > w.limit {
		return 0, io.ErrClosedPipe
	}
	w.written += len(p)
	return len(p), nil
}

func TestLevel1Assertions(t *testing.T) {
	Require(t, AssertTrue(true, ""))
	Require(t, AssertFalse(false, ""))
	Require(t, AssertEqual(tfv.Int64(1), tfv.Int64(1)))
	Require(t, AssertNotEqual(tfv.Int64(1), tfv.Int64(2)))
	Require(t, AssertBytesEqual([]byte{1, 2}, []byte{1, 2}))
	Require(t, AssertContains("hello world", "world"))
	Require(t, AssertCloseTo(1.001, 1.0, 0.01))
	Require(t, AssertCloseTo(math.Inf(1), math.Inf(1), 0.01))
	Require(t, AssertLen([]int{1, 2, 3}, 3))
	Require(t, AssertNilErr(nil))
	Require(t, AssertErr(errors.New("boom")))
	sentinel := errors.New("sentinel")
	Require(t, AssertErrIs(sentinel, sentinel))
	Require(t, AssertPanics(func() { panic("boom") }))
	Require(t, AssertNoPanic(func() {}))

	failures := []Verdict{
		AssertTrue(false, ""),
		AssertFalse(true, ""),
		AssertEqual(tfv.Int64(1), tfv.Int64(2)),
		AssertNotEqual(tfv.Int64(1), tfv.Int64(1)),
		AssertBytesEqual([]byte{1}, []byte{2}),
		AssertContains("hello", "xyz"),
		AssertCloseTo(1.5, 1.0, 0.01),
		AssertCloseTo(math.NaN(), 1.0, 0.01),
		AssertLen([]int{1}, 2),
		AssertNilErr(sentinel),
		AssertErr(nil),
		AssertErrIs(nil, sentinel),
		AssertErrIs(errors.New("other"), sentinel),
		AssertPanics(func() {}),
		AssertPanics(nil),
		AssertNoPanic(func() { panic("secret") }),
		AssertNoPanic(nil),
	}
	for i, v := range failures {
		if v.Passed {
			t.Errorf("failure case %d unexpectedly passed", i)
		}
		if !IsRegisteredFailureID(v.FailureID) {
			t.Errorf("failure case %d emitted unregistered ID %q", i, v.FailureID)
		}
	}
}

func TestSelfCorpus85CasesAndSabotageSetEquality(t *testing.T) {
	corpusText := loadSelfCorpusText(t)
	records, err := tfv.ParseFile(corpusText)
	if err != nil {
		t.Fatal(err)
	}
	if len(records) != SelfCorpusCaseCount {
		t.Fatalf("self-corpus record count = %d, want %d", len(records), SelfCorpusCaseCount)
	}

	suite, err := EvaluateSelfCorpus(corpusText)
	if err != nil {
		t.Fatal(err)
	}
	var out bytes.Buffer
	summary, outcomes, err := suite.RunRecorded(RunOptions{Seed: 0}, &out)
	if err != nil {
		t.Fatal(err)
	}
	if summary.Total != SelfCorpusCaseCount || summary.Passed != SelfCorpusCaseCount || summary.Failed != 0 || summary.Bailed || summary.ExitCode() != 0 {
		t.Fatalf("normal self-corpus failed: summary=%+v\n%s", summary, out.String())
	}
	if len(outcomes) != SelfCorpusCaseCount {
		t.Fatalf("outcomes = %d, want %d", len(outcomes), SelfCorpusCaseCount)
	}

	// Sabotage mode (TF01 §8.4): the set of failing IDs must equal the exact
	// set of deep_equal/error_is cases with verdict == "fail", each failing
	// with failure_id: "corpus-mismatch".
	expectedSabotageFails := make(map[string]bool)
	for _, r := range records {
		opVal, _ := r.Field("op")
		op, _ := opVal.AsText()
		if op == "deep_equal" || op == "error_is" {
			vVal, _ := r.Field("verdict")
			if vTxt, _ := vVal.AsText(); vTxt == "fail" {
				expectedSabotageFails[r.ID] = true
			}
		}
	}
	if len(expectedSabotageFails) == 0 {
		t.Fatal("no failing deep_equal/error_is cases in corpus")
	}

	var sabOut bytes.Buffer
	sabSummary, sabOutcomes, err := suite.RunRecorded(RunOptions{Seed: 42, Sabotage: true}, &sabOut)
	if err != nil {
		t.Fatal(err)
	}
	if sabSummary.Bailed || sabSummary.ExitCode() != 1 {
		t.Fatalf("sabotage summary unexpected: %+v", sabSummary)
	}
	gotSabotageFails := make(map[string]bool)
	for _, o := range sabOutcomes {
		if !o.Passed() {
			if o.Verdict.FailureID != FailureCorpusMismatch {
				t.Errorf("%s failed under sabotage with %q, want %q", o.ID, o.Verdict.FailureID, FailureCorpusMismatch)
			}
			gotSabotageFails[o.ID] = true
		}
	}
	if !reflect.DeepEqual(gotSabotageFails, expectedSabotageFails) {
		t.Fatalf("sabotage fail set mismatch:\n got: %v\nwant: %v", gotSabotageFails, expectedSabotageFails)
	}
}

func TestSelfCorpusNegativeControlsAndMalformedRecords(t *testing.T) {
	if _, err := EvaluateSelfCorpus("bad header\n"); !errors.Is(err, tfv.ErrInvalid) {
		t.Fatalf("bad TFV must fail EvaluateSelfCorpus: %v", err)
	}
	ctx := &Ctx{seed: 0, sabotage: false}
	malformed := []tfv.Record{
		{ID: "no-op"},
		{ID: "bad-op", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("nope")}}},
		{ID: "de-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("deep_equal")}}},
		{ID: "de-2", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("deep_equal")}, {Name: "actual", Value: tfv.Null()}}},
		{ID: "de-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("deep_equal")}, {Name: "actual", Value: tfv.Null()}, {Name: "expected", Value: tfv.Null()}, {Name: "verdict", Value: tfv.Text("maybe")}}},
		{ID: "de-4", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("deep_equal")}, {Name: "actual", Value: tfv.Null()}, {Name: "expected", Value: tfv.Null()}, {Name: "verdict", Value: tfv.Text("fail")}}},
		{ID: "de-5", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("deep_equal")}, {Name: "actual", Value: tfv.Null()}, {Name: "expected", Value: tfv.Null()}, {Name: "verdict", Value: tfv.Int64(1)}}},
		{ID: "ei-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("error_is")}}},
		{ID: "ei-2", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("error_is")}, {Name: "raised", Value: tfv.Int64(1)}}},
		{ID: "ei-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("error_is")}, {Name: "raised", Value: tfv.Null()}}},
		{ID: "fid-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("failure_id_valid")}}},
		{ID: "fid-2", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("failure_id_valid")}, {Name: "input", Value: tfv.Text("panic")}}},
		{ID: "fid-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("failure_id_valid")}, {Name: "input", Value: tfv.Text("panic")}, {Name: "valid", Value: tfv.Int64(1)}}},
		{ID: "sm-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("splitmix64")}}},
		{ID: "sm-2", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("splitmix64")}, {Name: "seed", Value: tfv.Int64(-1)}}},
		{ID: "sm-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("splitmix64")}, {Name: "seed", Value: tfv.Int64(0)}}},
		{ID: "sm-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("splitmix64")}, {Name: "seed", Value: tfv.Int64(0)}, {Name: "outputs", Value: tfv.Null()}}},
		{ID: "sm-4", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("splitmix64")}, {Name: "seed", Value: tfv.Int64(0)}, {Name: "outputs", Value: tfv.List(tfv.Null())}}},
		{ID: "fnv-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("fnv1a64")}}},
		{ID: "fnv-2", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("fnv1a64")}, {Name: "input", Value: tfv.Null()}}},
		{ID: "fnv-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("fnv1a64")}, {Name: "input", Value: tfv.Bytes(nil)}}},
		{ID: "sh-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("shuffle")}}},
		{ID: "sh-2", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("shuffle")}, {Name: "seed", Value: tfv.Int64(0)}}},
		{ID: "sh-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("shuffle")}, {Name: "seed", Value: tfv.Int64(0)}, {Name: "ids", Value: tfv.Null()}}},
		{ID: "sh-4", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("shuffle")}, {Name: "seed", Value: tfv.Int64(0)}, {Name: "ids", Value: tfv.List(tfv.Null())}}},
		{ID: "sh-5", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("shuffle")}, {Name: "seed", Value: tfv.Int64(0)}, {Name: "ids", Value: tfv.List()}}},
		{ID: "ss-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("sub_seed")}}},
		{ID: "ss-2", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("sub_seed")}, {Name: "seed", Value: tfv.Int64(0)}}},
		{ID: "ss-3", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("sub_seed")}, {Name: "seed", Value: tfv.Int64(0)}, {Name: "test_id", Value: tfv.Text("a")}}},
		{ID: "tr-1", Fields: []tfv.Field{{Name: "op", Value: tfv.Text("tfv_reject")}}},
	}
	for _, r := range malformed {
		v := CheckSelfCorpusRecord(ctx, r)
		if v.Passed || v.FailureID != FailureCorpusMalformed {
			t.Errorf("%s: got %+v, want corpus-malformed", r.ID, v)
		}
	}

	// Valid tfv_reject with a valid TFV file must fail with corpus-mismatch.
	v := CheckSelfCorpusRecord(ctx, tfv.Record{
		ID: "tr-accept",
		Fields: []tfv.Field{
			{Name: "op", Value: tfv.Text("tfv_reject")},
			{Name: "text", Value: tfv.Text("tfv 1\nr R0\n")},
		},
	})
	if v.Passed || v.FailureID != FailureCorpusMismatch {
		t.Fatalf("accepted tfv_reject must fail with corpus-mismatch, got %+v", v)
	}
}
