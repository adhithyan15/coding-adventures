package npm

// The interval work and the mapping back, on small hand-made shapes.

import (
	"runtime"
	"strconv"
	"strings"
	"testing"
	"time"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

var itoa = strconv.Itoa

// picture draws what ran, one character a unit.
func picture(ran []bool) string {
	var b strings.Builder
	for _, r := range ran {
		b.WriteByte(map[bool]byte{true: '#', false: '.'}[r])
	}
	return b.String()
}

func fn(name string, triples ...int) v8Function {
	f := v8Function{Name: name}
	for i := 0; i < len(triples); i += 3 {
		f.Ranges = append(f.Ranges, v8Range{triples[i], triples[i+1], triples[i+2]})
	}
	return f
}

func TestNestedRanges(t *testing.T) {
	for name, c := range map[string]struct {
		entries  [][]v8Function
		want     string
		uncalled int
	}{
		"a block overrides its function": {[][]v8Function{{fn("", 0, 10, 1, 2, 5, 0)}}, "##...#####", 0},
		"a block inside a block":         {[][]v8Function{{fn("", 0, 10, 1, 1, 9, 0, 3, 6, 4)}}, "#..###...#", 0},
		"siblings, touching":             {[][]v8Function{{fn("", 0, 10, 1, 1, 3, 0, 3, 5, 2, 5, 7, 0)}}, "#..##..###", 0},
		"a block at the end":             {[][]v8Function{{fn("", 0, 10, 1, 6, 10, 0)}}, "######....", 0},
		"an uncalled function":           {[][]v8Function{{fn("", 0, 10, 1), fn("f", 2, 8, 0)}}, "##......##", 1},
		"a called one in an uncalled": {[][]v8Function{{fn("", 0, 10, 1), fn("f", 1, 9, 0), fn("g", 3, 5, 1)}},
			"#..##....#", 1},
		"an empty range": {[][]v8Function{{fn("", 0, 10, 1, 4, 4, 0)}}, "##########", 0},
		// Two processes: a unit ran if it ran in either, and a function is
		// uncalled only if neither called it.
		"two processes": {[][]v8Function{
			{fn("", 0, 10, 1, 2, 4, 0, 6, 8, 0), fn("f", 8, 9, 0)},
			{fn("", 0, 10, 1, 3, 4, 0, 6, 8, 0), fn("f", 8, 9, 3)}}, "###.##..##", 0},
		"one extent, two counts": {[][]v8Function{{fn("", 0, 10, 1), fn("a", 2, 8, 5), fn("b", 2, 8, 0)}}, "##......##", 1},
	} {
		var entries []v8Script
		for _, f := range c.entries {
			entries = append(entries, v8Script{Functions: f})
		}
		ran, uncalled, err := executed(entries, 10)
		if err != nil || picture(ran) != c.want || len(uncalled) != c.uncalled {
			t.Error(name, err, picture(ran), uncalled)
		}
	}
	if _, _, err := executed([]v8Script{{Functions: []v8Function{fn("", 0, 10, 1, 1, 5, 1, 3, 8, 0)}}}, 10); err == nil {
		t.Error("overlapping ranges were accepted")
	}
}

// The limits are applied while a file is read, so a file of very many small
// objects is refused without first being held: decoding 24 MiB of "{}," into
// structures costs gigabytes.
func TestTooManyOfAnythingFailsEarly(t *testing.T) {
	many := func(n int, one string) string { return strings.Repeat(one+",", n-1) + one }
	for what, file := range map[string]string{
		"scripts":   `{"result":[` + many(8_000_000, `{}`) + `]}`,
		"functions": `{"result":[{"functions":[` + many(8_000_000, `{}`) + `]}]}`,
		"ranges":    `{"result":[{"functions":[{"ranges":[` + many(8_000_000, `{}`) + `]}]}]}`,
	} {
		data := [][]byte{[]byte(file)}
		var before, after runtime.MemStats
		runtime.GC()
		runtime.ReadMemStats(&before)
		_, err := readRanges(data, nil)
		runtime.ReadMemStats(&after)
		if err == nil || !strings.Contains(err.Error(), what) {
			t.Fatal(what, err)
		}
		// Everything ever allocated on the way, not only what was kept.
		if spent := after.TotalAlloc - before.TotalAlloc; spent > 768<<20 {
			t.Error(what, "allocated", spent>>20, "MiB")
		}
	}
}

func TestRawCoverageIsReadStrictly(t *testing.T) {
	const good = `{"result":[{"scriptId":"1","url":"file:///a.js","functions":[{"functionName":"","ranges":` +
		`[{"startOffset":0,"endOffset":1,"count":1}],"isBlockCoverage":true}]}],"timestamp":1.5,` +
		`"source-map-cache":{"file:///a.js":{"lineLengths":[1],"data":null}}}`
	got, err := readRanges([][]byte{[]byte(good)}, map[string]bool{"/a.js": true})
	if err != nil || len(got["/a.js"]) != 1 || got["/a.js"][0].Functions[0].Ranges[0] != (v8Range{0, 1, 1}) {
		t.Fatal(got, err)
	}
	for name, c := range map[string][2]string{
		"a result twice":     {`"result":[`, `"result":[],"result":[`},
		"a url twice":        {`"url":`, `"url":"file:///b.js","url":`},
		"ranges twice":       {`"ranges":`, `"ranges":[],"ranges":`},
		"a count twice":      {`"count":1`, `"count":0,"count":1`},
		"Result":             {`"result":[`, `"Result":[`},
		"URL":                {`"url"`, `"URL"`},
		"Count":              {`"count"`, `"Count"`},
		"an unknown key":     {`"count":1`, `"count":1,"extra":1`},
		"a fraction":         {`"count":1`, `"count":1.5`},
		"a string count":     {`"count":1`, `"count":"1"`},
		"a number url":       {`"url":"file:///a.js"`, `"url":1`},
		"an object for list": {`"ranges":[`, `"ranges":{`},
		"data after":         {`"data":null}}}`, `"data":null}}}{}`},
		"cut short":          {`"data":null}}}`, `"data":null}`},
	} {
		text := strings.Replace(good, c[0], c[1], 1)
		if _, err := readRanges([][]byte{[]byte(text)}, nil); text == good || err == nil {
			t.Error(name, err)
		}
	}
}

// A source is matched to its own built file, not to one whose path merely ends
// the same way.
func TestBuiltFilesAreMatchedExactly(t *testing.T) {
	host := newHost()
	host.files["src/a.ts"], host.files["src/src/a.ts"] = "export {};\n", "export {};\n"
	a := kp.Action{Name: "unit", Inputs: []string{"src/a.ts", "src/src/a.ts"}}
	var r kp.TestRunResult
	compiledEmpty(&a, &r)
	v := kp.Verdict{Passed: true}
	judgeRanges(&v, a, r, host)
	if !v.Passed {
		t.Fatal(v.Failures)
	}
	// Without src/a.ts's own files, "dist-unit/src/src/a.js" is not its build.
	a.BuiltFiles = a.BuiltFiles[2:]
	judgeRanges(&v, a, r, host)
	if len(v.Failures) != 1 || v.Failures[0].Detail != "src/a.ts has no built file to measure" {
		t.Fatal(v.Failures)
	}
}

// Text in a string that looks like a comment hides nothing that follows it.
func TestAStringIsNotAComment(t *testing.T) {
	for _, js := range []string{"a();\nx = \" //\"; evil();\n", "a();\nx = / //; evil();\n"} {
		m := measured(t, js, "AAAA", 5, len(js))
		if m.total != 6 || m.covered != 1 {
			t.Errorf("%q: %+v", js, m)
		}
	}
}

func TestScriptPaths(t *testing.T) {
	for _, c := range []struct{ dir, url string }{
		{"/tmp/a b", "file:///tmp/a%20b/dist/x.js"},
		{`C:\Users\r`, "file:///c:/Users/r/dist/x.js"},
		{`c:\Users\r`, "file:///C:/Users/r/dist/x.js"},
	} {
		got, ok := filePath(c.url)
		if !ok || got != scriptPath(c.dir, "dist/x.js") {
			t.Error(c.url, got, scriptPath(c.dir, "dist/x.js"))
		}
	}
	for _, url := range []string{"node:fs", "file://host/x", "file:///x#f", "%"} {
		if _, ok := filePath(url); ok {
			t.Error("took " + url)
		}
	}
}

// measured runs one hand-made file whose units from "from" to "to" did not run.
func measured(t *testing.T, js, mappings string, from, to int) measurement {
	t.Helper()
	s := compiledSource{source: "src/a.ts", js: "out/src/a.js", sourceMap: "out/src/a.js.map"}
	text := js + "//# sourceMappingURL=a.js.map\n"
	n := len([]rune(text))
	built := builtReader{map[string][]byte{s.js: []byte(text),
		s.sourceMap: []byte(`{"version":3,"sources":["../../src/a.ts"],"mappings":"` + mappings + `"}`)}}
	source := fakeHost{files: map[string]string{"src/a.ts": strings.Repeat("0123456789012345678901234567890123456789\n", 9)}}
	m, err := measure(s, []v8Script{{Functions: []v8Function{fn("", 0, n, 1, from, to, 0)}}}, built, source)
	if err != nil {
		t.Fatal(err)
	}
	return m
}

// Code the map does not account for is counted against the file, never
// dropped; comments and punctuation are not code.
func TestUnmappedCodeCountsAgainstTheFile(t *testing.T) {
	// Line 1 is mapped; the rest has no segment at all.
	const js = "a();\nhidden(1);  more();\n} // why\n/* c */ };\n"
	m := measured(t, js, "AAAA", 5, 45)
	if m.covered != 1 || m.total != 3 || !strings.Contains(m.missed[0], "out/src/a.js:2:1 (unmapped)") {
		t.Fatalf("%+v", m)
	}
	// The same code, run, is neither credited nor blamed.
	if m := measured(t, js, "AAAA", 0, 0); m.covered != 1 || m.total != 1 {
		t.Fatalf("%+v", m)
	}
	// Text before a line's first segment, and a segment naming no source.
	if m := measured(t, "x(); y();\n", "KAAA", 0, 4); m.covered != 1 || m.total != 2 {
		t.Fatalf("%+v", m)
	}
	if m := measured(t, "x(); y();\n", "A,KAAA", 0, 4); m.covered != 1 || m.total != 2 {
		t.Fatalf("%+v", m)
	}
}

// The inner lines of a comment that a segment opens are not code.
func TestCommentsAreNotCode(t *testing.T) {
	// Segments at the comment's start, at its end, and on the statement.
	m := measured(t, "/* one\n two();\n three */\nx();\n", "AAAA;;SAAA;AACA", 0, 24)
	if m.covered != 1 || m.total != 1 {
		t.Fatalf("%+v", m)
	}
	// A position is covered only if all that came from it ran.
	m = measured(t, "a(); a();\n", "AAAA,KAAA", 5, 9)
	if m.covered != 0 || m.total != 1 {
		t.Fatalf("%+v", m)
	}
}

func TestOnlyTheFirstUncalledAreNamed(t *testing.T) {
	s := compiledSource{source: "src/a.ts", js: "out/src/a.js", sourceMap: "out/src/a.js.map"}
	text := "x\n//# sourceMappingURL=a.js.map\n"
	built := builtReader{map[string][]byte{s.js: []byte(text),
		s.sourceMap: []byte(`{"version":3,"sources":["../../src/a.ts"],"mappings":"AAAA"}`)}}
	functions := []v8Function{fn("", 0, len(text), 1)}
	for i := 0; i < 9; i++ {
		functions = append(functions, fn("f"+itoa(i), 0, 1, 0))
	}
	m, err := measure(s, []v8Script{{Functions: functions}}, built, fakeHost{files: map[string]string{"src/a.ts": "x\n"}})
	if err != nil || len(m.uncalled) != shown+1 || m.uncalled[shown] != "and 4 more" || m.uncalled[0] != "f0 at src/a.ts:1" {
		t.Fatal(m.uncalled, err)
	}
}

func TestModuleWithNoCode(t *testing.T) {
	if m := measured(t, "export {};\n", "", 0, 0); !m.empty || m.total != 0 {
		t.Fatalf("%+v", m)
	}
	v := kp.Verdict{Passed: true}
	reportRanges(&v, "src/a.ts", measurement{})
	if v.Passed || codes(v) != "range-not-measured" {
		t.Fatal(codes(v))
	}
}

// The search for a quote before a comment runs once over a line.  Rescanning
// the line's start after each run of text took minutes for these; both are
// well within the limit on a built file.  Each case takes about 0.1 s here
// and about 0.45 s under -race; the 10 s ceiling leaves room for a slow CI
// runner with coverage on, and the quadratic scan still overshoots it by
// orders of magnitude.
func TestALongLineIsMeasuredQuickly(t *testing.T) {
	const units = 1 << 20
	words := strings.Repeat("a ", units/2)
	for name, c := range map[string]struct {
		mappings string
		total    int // the one mapped position of line 1, and the unmapped runs
	}{
		// One stretch of text with many runs in it.
		"no segment": {"AAAA", 1 + units/2},
		// Many stretches of one run each: a segment naming no source at every
		// second column of line 2.
		"many segments": {"AAAA;A" + strings.Repeat(",E", units/4-1), 1 + units/2},
	} {
		js := "a();\n" + words + "\n"
		start := time.Now()
		m := measured(t, js, c.mappings, 5, len(js))
		if spent := time.Since(start); spent > 10*time.Second {
			t.Error(name, "took", spent)
		}
		if m.covered != 1 || m.total != c.total {
			t.Error(name, m.covered, m.total)
		}
	}
}

// A quote anywhere earlier on the line, also in an earlier segment's stretch,
// keeps a later comment counted; a line without one drops it, whatever the
// lines before it held.
func TestAQuoteIsRememberedForItsLineOnly(t *testing.T) {
	const js = "a();\nq(\"s\"); /* c */\nb(); /* d */\n"
	// Without segments, then with line 2 cut in two after the quote.
	for _, mappings := range []string{"AAAA", "AAAA;A,M"} {
		m := measured(t, js, mappings, 5, len(js))
		// Line 2: q("s"); and /*, c, */.  Line 3: b(); alone.
		if m.covered != 1 || m.total != 6 {
			t.Errorf("%q: %d of %d, %v", mappings, m.covered, m.total, m.missed)
		}
	}
}

// A value that is skipped may not nest without limit: the decoder keeps every
// open bracket, so depth alone would cost gigabytes.
func TestDeepNestingIsRefused(t *testing.T) {
	nest := func(depth int) string { return strings.Repeat("[", depth) + strings.Repeat("]", depth) }
	// Each place where a value is skipped.
	places := map[string]string{
		"timestamp":        `{"result":[],"timestamp":%s}`,
		"source-map-cache": `{"result":[],"source-map-cache":{"a":%s}}`,
		"scriptId":         `{"result":[{"scriptId":%s}]}`,
		"isBlockCoverage":  `{"result":[{"functions":[{"isBlockCoverage":%s}]}]}`,
	}
	for where, file := range places {
		// The object around the cache's entry is one level of its own.
		most := maxSkipDepth
		if where == "source-map-cache" {
			most--
		}
		if _, err := readRanges([][]byte{[]byte(strings.Replace(file, "%s", nest(most), 1))}, nil); err != nil {
			t.Error(where, "at the limit:", err)
		}
		_, err := readRanges([][]byte{[]byte(strings.Replace(file, "%s", nest(most+1), 1))}, nil)
		if err == nil || !strings.Contains(err.Error(), "nests more than 64 deep") {
			t.Error(where, "over the limit:", err)
		}
	}
	// Never closed, and as long as the files may be.
	for _, bracket := range []string{"[", `{"a":`} {
		head := `{"timestamp":`
		data := [][]byte{[]byte(head + strings.Repeat(bracket, (maxRangeBytes-len(head))/len(bracket)))}
		var before, after runtime.MemStats
		runtime.GC()
		runtime.ReadMemStats(&before)
		_, err := readRanges(data, nil)
		runtime.ReadMemStats(&after)
		if err == nil || !strings.Contains(err.Error(), "nests more than") {
			t.Fatal(bracket, err)
		}
		if spent := after.TotalAlloc - before.TotalAlloc; spent > 1<<20 {
			t.Error(bracket, "allocated", spent>>10, "KiB")
		}
	}
}
