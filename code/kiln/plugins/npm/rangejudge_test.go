package npm

// The range judge's planted controls (KILN22 section 4.5).  Each case under
// testdata/range was compiled by the real compiler and run by the real runtime
// (generate.sh there), so the maps, ranges and lcov records are theirs.  Every
// fault is paired with its negative control: what the line and branch floors
// say of the same run.

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// planted is one fixture put in the place of src/lz77.ts.
type planted struct {
	host   fakeHost
	action kp.Action
	result kp.TestRunResult
}

func fixture(t *testing.T, name string) planted {
	t.Helper()
	read := func(file string) []byte {
		data, err := os.ReadFile("testdata/range/" + file)
		if err != nil {
			t.Fatal(err)
		}
		return data
	}
	p := planted{host: newHost(), action: unit(t)}
	p.host.files["src/lz77.ts"] = string(read(name + ".ts"))
	p.result = kp.TestRunResult{
		TAP:     []byte(tapOf(good())),
		LCOV:    read(name + "/lcov.info"),
		Ranges:  [][]byte{read(name + "/v8.json")},
		WorkDir: "/work",
		Built: map[string][]byte{
			"dist-unit/src/lz77.js":     read(name + "/lz77.js"),
			"dist-unit/src/lz77.js.map": read(name + "/lz77.js.map"),
		},
	}
	return p
}

func (p planted) judge(t *testing.T) kp.Verdict {
	t.Helper()
	v, err := New().Judge(p.action, p.result, p.host, p.host)
	if err != nil {
		t.Fatal(err)
	}
	return v
}

// lcovOnly is the judge as it was: the same records under judgeCoverage alone.
func (p planted) lcovOnly() kp.Verdict {
	v := kp.Verdict{Passed: true}
	judgeCoverage(&v, p.result, p.action.Inputs)
	return v
}

// floors is what the runtime's own 95/95 line and branch thresholds see.
func (p planted) floors(t *testing.T) (line, branch bool) {
	t.Helper()
	records, err := parseRecords(string(p.result.LCOV))
	if err != nil {
		t.Fatal(err)
	}
	r := records["src/lz77.ts"]
	return enough(r.linesHit, r.linesFound), enough(r.branchesHit, r.branchesFound)
}

func codes(v kp.Verdict) string {
	var out []string
	for _, f := range v.Failures {
		out = append(out, f.Code)
	}
	return strings.Join(out, " ")
}

func TestExpandAsksForRanges(t *testing.T) {
	a := unit(t)
	if a.RangeDir != rangeDir || len(a.LastEnv) != 1 || a.LastEnv[0] != (kp.Env{Name: "NODE_V8_COVERAGE", Value: "{tmp}/v8-coverage"}) {
		t.Fatal(a.LastEnv, a.RangeDir)
	}
	if strings.Join(a.BuiltFiles, " ") != "dist-unit/src/lz77.js dist-unit/src/lz77.js.map" {
		t.Fatal(a.BuiltFiles)
	}
}

func TestRangeJudgePassesWhatRan(t *testing.T) {
	v := fixture(t, "all-run").judge(t)
	if !v.Passed || v.Coverage[0].Range != 10000 {
		t.Fatalf("%+v", v)
	}
}

// A block that never runs, on one line of a called function: every line runs
// and one branch of 28 is missed.
func TestUntakenBlockOnOneLine(t *testing.T) {
	p := fixture(t, "one-line-block")
	if line, branch := p.floors(t); !line || !branch {
		t.Fatal("the floors refuse the plant, so it proves nothing")
	}
	if v := p.lcovOnly(); !v.Passed {
		t.Fatal("the lcov judge refuses the plant: " + codes(v))
	}
	v := p.judge(t)
	if v.Passed || codes(v) != "range-coverage" {
		t.Fatal(v.Passed, codes(v))
	}
	// The same code over many lines measures the same: layout does not count.
	wide := fixture(t, "many-line-block")
	w := wide.judge(t)
	if w.Coverage[0].Range != v.Coverage[0].Range || v.Coverage[0].Range >= 9500 {
		t.Fatal(v.Coverage[0].Range, w.Coverage[0].Range)
	}
	if line, _ := wide.floors(t); line {
		t.Fatal("spread over lines, the line floor should see it")
	}
}

// An uncalled function on one line, small enough for the share rule.  The line
// and branch floors pass it; the lcov judge has refused it since slice 1d's
// function rule, and the range judge refuses it from the ranges as well.
func TestUncalledFunctionOnOneLine(t *testing.T) {
	p := fixture(t, "one-line-uncalled")
	if line, branch := p.floors(t); !line || !branch {
		t.Fatal("the floors refuse the plant, so it proves nothing")
	}
	v := p.judge(t)
	if v.Coverage[0].Range < 9500 || codes(v) != "function-coverage range-uncalled-function" {
		t.Fatal(v.Coverage[0].Range, codes(v))
	}
	if !strings.Contains(v.Failures[1].Detail, "never at src/lz77.ts:") {
		t.Fatal(v.Failures[1].Detail)
	}
	// Records that claim the function ran do not sway the ranges.
	p.result.LCOV = []byte(strings.NewReplacer("FNDA:0,never", "FNDA:1,never", "FNH:1", "FNH:2").Replace(string(p.result.LCOV)))
	if v := p.lcovOnly(); !v.Passed {
		t.Fatal("the lcov judge refuses forged records: " + codes(v))
	}
	if v := p.judge(t); codes(v) != "range-uncalled-function" {
		t.Fatal(codes(v))
	}
}

// The known blind spot, pinned (section 4.5, "What it still does not show"):
// none of the code gaps.ts skips is reported as skipped by V8, so every
// position reads as executed.
//
// What V8 said is read from a stored file, which changes only when generate.sh
// is run again.  So this fails when a judge change starts to see one of these,
// and when regenerated fixtures show that a runtime does; moving the runtime
// pin does not by itself run the new runtime here.
// TestFixturesWereMadeByThePinnedRuntime is what insists on regenerating.
// Either way, update the specification's list.
func TestCodeV8ReportsAsExecutedThoughItDidNotRun(t *testing.T) {
	p := fixture(t, "gaps")
	m := p.measure(t)
	if m.total == 0 || m.covered != m.total || len(m.uncalled) != 0 {
		t.Fatal(m.covered, m.total, m.missed, m.uncalled)
	}
	// Each case is there, as the compiler wrote it, and was not rewritten.
	for _, shape := range []string{"boom(); eat(1)", "??=", "||=", "&&=", "a = eat(1) + eat(1)) {",
		"{ a = eat(1) + eat(1) } = o", "eat(boom() + eat(1))", "i += eat(1) + eat(1)",
		"do { return 1; } while (eat(1));", "for (let i = 0; i < 0; i += eat(1)) { }", "try { boom(); eat(1); eat(1); }"} {
		if !strings.Contains(strings.Join(strings.Fields(string(p.result.Built["dist-unit/src/lz77.js"])), " "), shape) {
			t.Error("the compiled file has no " + shape)
		}
	}
	// The whole judge sees full range coverage too.  (The fixture misses the
	// branch floor for its own reasons.)
	if v := p.judge(t); codes(v) != "branch-coverage" || v.Coverage[0].Range != 10000 {
		t.Fatalf("%+v", v)
	}
}

// The fixtures' measurements, as they were before the search for quotes was
// made to run once over a line instead of once per stretch of text.  A faster
// judge must not be a different one.
func TestRangeMeasurementsOfTheFixtures(t *testing.T) {
	for name, want := range map[string]struct {
		covered, total   int
		missed, uncalled string
	}{
		"all-run": {185, 185, "", ""},
		"one-line-block": {190, 367,
			"src/lz77.ts:29:20 src/lz77.ts:29:24 src/lz77.ts:29:29 src/lz77.ts:29:32 src/lz77.ts:29:35", ""},
		"many-line-block": {190, 367,
			"src/lz77.ts:30:5 src/lz77.ts:30:9 src/lz77.ts:30:14 src/lz77.ts:30:17 src/lz77.ts:31:5", ""},
		"one-line-uncalled": {331, 337,
			"src/lz77.ts:60:7 src/lz77.ts:60:17 src/lz77.ts:60:35 src/lz77.ts:60:42 src/lz77.ts:60:44",
			"never at src/lz77.ts:60"},
	} {
		m := fixture(t, name).measure(t)
		if m.covered != want.covered || m.total != want.total || strings.Join(m.missed, " ") != want.missed ||
			strings.Join(m.uncalled, " ") != want.uncalled {
			t.Errorf("%s: %+v", name, m)
		}
	}
}

// measure is the range judge's measurement of the fixture's planted source.
func (p planted) measure(t *testing.T) measurement {
	t.Helper()
	source := compiledSource{source: "src/lz77.ts", js: "dist-unit/src/lz77.js", sourceMap: "dist-unit/src/lz77.js.map",
		script: "/work/dist-unit/src/lz77.js"}
	scripts, err := readRanges(p.result.Ranges, map[string]bool{source.script: true})
	if err != nil {
		t.Fatal(err)
	}
	m, err := measure(source, scripts[source.script], builtReader{p.result.Built}, p.host)
	if err != nil {
		t.Fatal(err)
	}
	return m
}

// The fixtures are the runtime's own output, so they say what it did only for
// the version that made them.  generate.sh records that version beside each;
// this compares it with the pack's pin, so that moving the pin without
// regenerating fails here.
func TestFixturesWereMadeByThePinnedRuntime(t *testing.T) {
	sources, err := filepath.Glob("testdata/range/*.ts")
	if err != nil || len(sources) == 0 {
		t.Fatal(sources, err)
	}
	for _, source := range sources {
		data, err := os.ReadFile(strings.TrimSuffix(source, ".ts") + "/node-version")
		if err != nil || strings.TrimSpace(string(data)) != runtimeVersion {
			t.Errorf("%s was not generated with Node %s (%q, %v): run generate.sh", source, runtimeVersion, data, err)
		}
	}
}

// Every input the range judge needs, missing or wrong, is a failure.
func TestRangeJudgeFailsClosed(t *testing.T) {
	const js, sourceMap = "dist-unit/src/lz77.js", "dist-unit/src/lz77.js.map"
	edit := func(name, old, new string) func(p *planted) {
		return func(p *planted) {
			text := string(p.result.Built[name])
			if !strings.Contains(text, old) {
				panic("cannot plant " + old)
			}
			p.result.Built[name] = []byte(strings.Replace(text, old, new, 1))
		}
	}
	ranges := func(files ...string) func(p *planted) {
		return func(p *planted) {
			p.result.Ranges = nil
			for _, f := range files {
				p.result.Ranges = append(p.result.Ranges, []byte(f))
			}
		}
	}
	entry := func(functions string) func(p *planted) {
		return ranges(`{"result":[{"url":"file:///work/` + js + `","functions":[` + functions + `]}]}`)
	}
	for name, c := range map[string]struct {
		code, detail string
		plant        func(p *planted)
	}{
		"no raw coverage":  {"range-unreadable", "no raw coverage", ranges()},
		"not JSON":         {"range-unreadable", "not JSON", ranges("x")},
		"no result":        {"range-unreadable", "no result list", ranges("{}")},
		"too many files":   {"range-unreadable", "more than 256", ranges(make([]string, maxRangeFiles+1)...)},
		"too many bytes":   {"range-unreadable", "larger than", ranges(strings.Repeat(" ", maxRangeBytes+1))},
		"another script":   {"range-not-measured", "no process", ranges(`{"result":[{"url":"file:///work/x/` + js + `","functions":[]}]}`)},
		"a copy by suffix": {"range-not-measured", "no process", func(p *planted) { p.result.WorkDir = "/other" }},
		"a query": {"range-not-measured", "no process",
			ranges(`{"result":[{"url":"file:///work/` + js + `?x","functions":[]}]}`)},
		"no functions":     {"range-unreadable", "whole script", entry("")},
		"a function alone": {"range-unreadable", "no range", entry(`{"ranges":[]}`)},
		"a short script":   {"range-unreadable", "whole script", entry(`{"ranges":[{"startOffset":0,"endOffset":9,"count":1}]}`)},
		"past the end":     {"range-unreadable", "does not fit", entry(`{"ranges":[{"startOffset":0,"endOffset":999999,"count":1}]}`)},
		"negative":         {"range-unreadable", "does not fit", entry(`{"ranges":[{"startOffset":-1,"endOffset":9,"count":1}]}`)},
		"not built":        {"range-unreadable", "was not built", func(p *planted) { delete(p.result.Built, js) }},
		"no map":           {"range-unreadable", "was not built", func(p *planted) { delete(p.result.Built, sourceMap) }},
		"no built file":    {"range-unreadable", "no built file", func(p *planted) { p.action.BuiltFiles = nil }},
		"no work dir":      {"range-unreadable", "no built file", func(p *planted) { p.result.WorkDir = "" }},
		"a huge script": {"range-unreadable", "larger than", func(p *planted) {
			p.result.Built[js] = []byte(strings.Repeat(" ", maxBuiltBytes+1))
		}},
		"a split line":      {"range-unreadable", "source-text-encoding", edit(js, "export", "\u2028export")},
		"another map named": {"range-unreadable", "naming its own map", edit(js, "lz77.js.map", "x.js.map")},
		"version 2":         {"range-unreadable", "version 3", edit(sourceMap, `"version":3`, `"version":2`)},
		"sections":          {"range-unreadable", "sections", edit(sourceMap, `"version":3`, `"version":3,"sections":[]`)},
		"a key twice":       {"range-unreadable", "appears twice", edit(sourceMap, `"version":3`, `"version":3,"version":3`)},
		"a bad root":        {"range-unreadable", "sourceRoot", edit(sourceMap, `"sourceRoot":""`, `"sourceRoot":1`)},
		"another source":    {"range-unreadable", "not a map of", edit(sourceMap, `../../src/lz77.ts`, `../../src/index.ts`)},
		"two sources":       {"range-unreadable", "exactly one source", edit(sourceMap, `"../../src/lz77.ts"`, `"../../src/lz77.ts","x"`)},
		"no mappings":       {"range-unreadable", "no mappings", edit(sourceMap, `"mappings"`, `"m"`)},
		"a bad digit":       {"range-unreadable", "malformed number", edit(sourceMap, `"mappings":"`, `"mappings":"!`)},
		"a short segment":   {"range-unreadable", "wrong size", edit(sourceMap, `"mappings":"`, `"mappings":"AA,`)},
		"a second source":   {"range-unreadable", "outside its files", edit(sourceMap, `"mappings":"`, `"mappings":"ACAA,`)},
		"a far line":        {"range-unreadable", "outside src/lz77.ts", edit(sourceMap, `"mappings":"`, `"mappings":"AAggCA;`)},
		"a far column":      {"range-unreadable", "column outside", edit(sourceMap, `"mappings":"`, `"mappings":"ggCAAA,`)},
		"too many lines":    {"range-unreadable", "more lines", edit(sourceMap, `"mappings":"`, `"mappings":"`+strings.Repeat(";", 500))},
		"too many segments": {"range-unreadable", "segments", edit(sourceMap, `"mappings":"`, `"mappings":"`+strings.Repeat(",", maxSegments))},
		"an empty map": {"range-coverage", "", func(p *planted) {
			p.result.Built[sourceMap] = []byte(`{"version":3,"sources":["../../src/lz77.ts"],"mappings":""}`)
			noneRan(p)
		}},
	} {
		p := fixture(t, "all-run")
		c.plant(&p)
		v := p.judge(t)
		found := false
		for _, f := range v.Failures {
			found = found || f.Code == c.code && strings.Contains(f.Detail, c.detail)
		}
		if v.Passed || !found {
			t.Error(name, v.Failures)
		}
	}
}

// noneRan says the module was loaded and nothing inside it ran.
func noneRan(p *planted) {
	n := len(p.result.Built["dist-unit/src/lz77.js"])
	p.result.Ranges = [][]byte{[]byte(`{"result":[{"url":"file:///work/dist-unit/src/lz77.js","functions":[{"ranges":[{"startOffset":0,"endOffset":` +
		itoa(n) + `,"count":0}]}]}]}`)}
}
