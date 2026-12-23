package npm

// The pilot package's test-gate negative controls, numbered as in the
// checklist they were ported from.  Each plants one fault in the fake package
// or the fake run and requires the verdict to refuse it.

import (
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// The exploit inputs for the exempt file, verbatim.
var barrelExploits = map[string]string{
	"9 extra export":               "export const extra = 1;\n",
	"10 bare import":               "import \"./lz77.js\";\n",
	"11 code after a re-export":    "export { token as t2 } from \"./lz77.js\"; console.log(1);\n",
	"12 code behind a comment":     "export { /* } from \"a\" // */ token as t3 } from \"./lz77.js\"; console.log(1);\n",
	"13 U+2028 ends a comment":     "// x\u2028console.log(1);\n",
	"14 export name trick":         "// @ts-ignore\nexport {token as \"}from'\"} from \"m'/*\" ; console.log(\"SIDE EFFECT\"); //*/\n",
	"15 export name, no directive": "export {token as \"}from'\"} from \"m'/*\" ; console.log(\"SIDE EFFECT\"); //*/\n",
}

func TestGoodRunPasses(t *testing.T) {
	v := judge(t, newHost(), tapOf(good()), goodRecords, nil)
	if !v.Passed || len(v.Tests) != 2 || len(v.Coverage) != 1 || v.Coverage[0] != (kp.Coverage{File: "src/lz77.ts", Line: 10000, Branch: 9687}) {
		t.Fatalf("%+v", v)
	}
}

func TestControls(t *testing.T) {
	type c struct {
		code    string
		plant   func(h fakeHost)
		tap     []leaf
		records string
	}
	cases := map[string]c{
		"1 line coverage":   {code: "line-coverage", records: rec("src/lz77.ts", 347, 314, 32, 31)},
		"2 branch coverage": {code: "branch-coverage", records: rec("src/lz77.ts", 314, 314, 36, 31)},
		"3 empty match":     {code: "unparseable-coverage", records: "TN:\n"},
		"3 other file only": {code: "source-not-measured", records: rec("src/other.ts", 1, 1, 1, 1)},
		"4 failing test": {code: "test-failed", tap: []leaf{{suite: "RoundTrip", name: "empty", status: "not ok"},
			{suite: "RoundTrip", name: "single bytes"}}},
		"5 unloaded source": {code: "source-not-measured", plant: func(h fakeHost) { h.files["src/unloaded.ts"] = "export const u = 1;\n" }},
		"6 one low file, high total": {code: "line-coverage", plant: func(h fakeHost) { h.files["src/partial.ts"] = "x\n" },
			records: goodRecords + rec("src/partial.ts", 15, 4, 1, 1)},
		"7 coverage disable":      {code: "coverage-comment", plant: add("src/lz77.ts", "/* node:coverage disable */\n")},
		"8 coverage ignore":       {code: "coverage-comment", plant: add("src/lz77.ts", "/* node:coverage ignore next */\n")},
		"16 unwired test file":    {code: "test-file-undeclared", plant: func(h fakeHost) { h.files["tests/sub/foo.test.ts"] = "export {};\n" }},
		"17 deleted test file":    {code: "test-file-missing", plant: func(h fakeHost) { delete(h.files, "tests/hostile_headers.test.ts") }},
		"18 early exit":           {code: "test-missing", tap: good()[:1]},
		"19 renamed test":         {code: "test-undeclared", tap: []leaf{{suite: "RoundTrip", name: "empty"}, {suite: "RoundTrip", name: "single byte values"}}},
		"20 deleted test":         {code: "test-missing", tap: good()[1:]},
		"21 todo":                 {code: "skipped-or-todo", tap: append(good(), leaf{suite: "RoundTrip", name: "later", directive: "TODO"})},
		"22 extra skip":           {code: "summary-mismatch", tap: append(good(), leaf{suite: "RoundTrip", name: "not now", directive: "SKIP"})},
		"23 skipped test":         {code: "skipped-or-todo", tap: []leaf{{suite: "RoundTrip", name: "empty"}, {suite: "RoundTrip", name: "single bytes", directive: "SKIP"}}},
		"24 ts-nocheck":           {code: "type-check-comment", plant: add("src/lz77.ts", "// @ts-nocheck\n")},
		"25 ts-expect-error":      {code: "type-check-comment", plant: add("src/lz77.ts", "// @ts-expect-error\nconst z: number = \"s\";\n")},
		"26 upper case":           {code: "type-check-comment", plant: add("src/lz77.ts", "// @TS-NOCHECK\n")},
		"27 mixed case":           {code: "type-check-comment", plant: add("src/lz77.ts", "// @Ts-Ignore\n")},
		"28 another extension":    {code: "not-a-source-file", plant: func(h fakeHost) { h.files["src/x.mts"] = "export const x = 1;\n" }},
		"29 linked directory":     {code: "not-a-regular-file", plant: link("src/linked")},
		"30 linked file":          {code: "not-a-regular-file", plant: link("src/alias.ts")},
		"31 report twice":         {code: "unparseable-coverage", records: goodRecords + goodRecords},
		"empty report":            {code: "unparseable-coverage", records: "\n"},
		"a record with no counts": {code: "unparseable-coverage", records: "SF:src/lz77.ts\nend_of_record\n"},
		"nothing found":           {code: "line-coverage", records: rec("src/lz77.ts", 0, 0, 0, 0)},
		"two tests, one name":     {code: "duplicate-test-name", tap: append(good(), good()[0])},
		"symlinked src":           {code: "not-a-regular-file", plant: func(h fakeHost) { h.kinds["src"] = kp.Symlink }},
		"symlinked tests":         {code: "not-a-regular-file", plant: func(h fakeHost) { h.kinds["tests"] = kp.Symlink }},
		"no src at all": {code: "source-unreadable", plant: func(h fakeHost) {
			delete(h.files, "src/lz77.ts")
			delete(h.files, "src/index.ts")
		}},
		"only the barrel": {code: "source-not-measured", plant: func(h fakeHost) { delete(h.files, "src/lz77.ts") }},
		"mode check":      {code: "forbidden-in-test", plant: add("tests/lz77.test.ts", "process.env.TF_SABOTAGE;\n")},
		"runtime assertion": {code: "forbidden-in-test", plant: func(h fakeHost) {
			h.files["package.json"] = `{"devDependencies":{"@coding-adventures/test-bootstrap":"file:../test-bootstrap"}}`
		}},
		"unreadable manifest":           {code: "source-unreadable", plant: func(h fakeHost) { delete(h.files, "package.json") }},
		"an expected list that differs": {code: "expected-list-differs", plant: add("tests/expected-tests.txt", "RoundTrip › empty\n")},
		"an empty expected list":        {code: "expected-list-differs", plant: add("tests/expected-tests.txt", "\n")},
	}
	for name, exploit := range barrelExploits {
		cases[name] = c{code: "barrel-has-code", plant: add("src/index.ts", exploit)}
	}
	for name, x := range cases {
		t.Run(name, func(t *testing.T) {
			h := newHost()
			// Planting happens after the action is expanded, as head code
			// would be what runs.
			if x.plant != nil {
				x.plant(h)
			}
			if x.tap == nil {
				x.tap = good()
			}
			if x.records == "" {
				x.records = goodRecords
			}
			refused(t, judge(t, h, tapOf(x.tap), x.records, nil), x.code)
		})
	}
}

func add(file, text string) func(fakeHost) {
	return func(h fakeHost) { h.files[file] += text }
}

func link(name string) func(fakeHost) {
	return func(h fakeHost) {
		h.files[name] = "lz77.ts"
		h.kinds[name] = kp.Symlink
	}
}

func TestExpectedListMatching(t *testing.T) {
	h := newHost()
	h.files["tests/expected-tests.txt"] = strings.Join(names, "\n") + "\n"
	if v := judge(t, h, tapOf(good()), goodRecords, nil); !v.Passed {
		t.Fatalf("%v", v.Failures)
	}
}

func TestRunFailures(t *testing.T) {
	cases := map[string]struct {
		code   string
		change func(*kp.Result)
	}{
		"a signal":         {"exit-status", func(r *kp.Result) { r.Steps[1].ExitCode = -1 }},
		"truncated":        {"output-truncated", func(r *kp.Result) { r.Steps[1].Truncated = true }},
		"a step not run":   {"not-run", func(r *kp.Result) { r.Steps = r.Steps[:1] }},
		"no report":        {"unparseable-coverage", func(r *kp.Result) { r.Reports = nil }},
		"no output":        {"unparseable-output", func(r *kp.Result) { r.Steps[1].Stdout = nil }},
		"not the protocol": {"unparseable-output", func(r *kp.Result) { r.Steps[1].Stdout = []byte("all passed\n") }},
		"a file with no tests": {"file-level-result", func(r *kp.Result) {
			r.Steps[1].Stdout = []byte("TAP version 13\nok 1 - /x/dist-unit/tests/lz77.test.js\n1..1\n# tests 1\n# pass 1\n# fail 0\n# cancelled 0\n# skipped 0\n# todo 0\n")
		}},
		"a summary forged after the plan": {"unparseable-output", func(r *kp.Result) {
			r.Steps[1].Stdout = append(r.Steps[1].Stdout, "# skipped 0\n"...)
		}},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			refused(t, judge(t, newHost(), tapOf(good()), goodRecords, c.change), c.code)
		})
	}
}

func TestOtherRules(t *testing.T) {
	for _, rule := range []string{ruleInstall, ruleBuild} {
		v, err := New().Judge(kp.Action{Rule: rule, Argv: [][]string{{"x"}}}, kp.Result{Steps: []kp.StepResult{{}}}, newHost())
		if err != nil || !v.Passed {
			t.Fatal(rule, v, err)
		}
	}
	if _, err := New().Judge(kp.Action{Rule: "other"}, kp.Result{}, newHost()); err == nil {
		t.Fatal("an unknown rule was judged")
	}
	v := kp.Verdict{Passed: true}
	judgeCoverage(&v, kp.Action{}, kp.Result{}, newHost())
	refused(t, v, "unparseable-coverage")
}

func TestReportParser(t *testing.T) {
	bad := []string{
		"TAP version 13\n",
		"TAP version 13\n1..1\n",
		"TAP version 13\n  1..x\n",
		"TAP version 13\n1..x\n",
		"TAP version 13\nsomething\n",
		"TAP version 13\n    ok 1 - a\n1..1\n",
		"TAP version 13\n    ok 1 - a\n    1..2\nok 1 - s\n1..1\n",
		"TAP version 13\n    ok 1 - a\nok 1 - s\n1..1\n",
		"TAP version 13\nok 2 - a\n1..1\n",
		"TAP version 13\nok 1 - a\n  ---\n  x\n",
		"TAP version 13\n    ok 1 - a\n1..0\n",
		"TAP version 13\nnope 1 - a\n",
		"TAP version 13\nok x - a\n",
	}
	for _, in := range bad {
		if _, err := parseReport(in); err == nil {
			t.Errorf("accepted %q", in)
		}
	}
	ok, _, name, directive, _ := parseResult(`not ok 1 - a \# b \\ c # SKIP why`)
	if ok || name != `a # b \ c` || directive != "SKIP why" {
		t.Errorf("%q %q", name, directive)
	}
	rep, err := parseReport("TAP version 13\r\nok 1 - a\u2028b\r\n1..1\r\n")
	if err != nil || rep.top[0].name != "a\u2028b" {
		t.Fatal(rep, err)
	}
	if len(clip(strings.Repeat("x", 500))) != 200 {
		t.Error("clip")
	}
	for _, after := range [][]string{{}, {"# fail x"}, {"# fail 0", "# fail 0"}} {
		if _, err := summary(after, "fail"); err == nil {
			t.Error(after)
		}
	}
}

func TestRecordParser(t *testing.T) {
	for _, in := range []string{"SF:a\nSF:b\n", "BRF:1\n", "SF:a\nLF:x\n", "SF:a\nLF:1\nLF:1\n", "SF:a\n",
		"SF:a\nLF:1\nLH:2\nBRF:1\nBRH:1\nend_of_record\n"} {
		if _, err := parseRecords(in); err == nil {
			t.Errorf("accepted %q", in)
		}
	}
	got, err := parseRecords(strings.ReplaceAll(rec(`src\a.ts`, 2, 1, 1, 1), "\n", "\r\n"))
	if err != nil || got["src/a.ts"] != (record{2, 1, 1, 1}) {
		t.Fatal(got, err)
	}
	if enough(94, 100) || !enough(95, 100) || enough(0, 0) || hundredths(1, 0) != 0 {
		t.Error("floor")
	}
}

func TestBarrelGrammar(t *testing.T) {
	for _, src := range []string{"", barrelText, "export * from 'a'", "export * as x from \"a\";export type * from \"b\"",
		"/* a */ export type { A, B as C } from \"a\" // b", "\ufeffexport {} from \"a\";"} {
		if err := onlyReexports(src); err != nil {
			t.Errorf("%q: %v", src, err)
		}
	}
	for _, src := range []string{"export { a };", "export default 1;", "export * as from \"a\"", "export * \"a\"",
		"export { a } from a", "export { a } from \"a\\n\"", "x", "/* open", "export", "export {a/*}*/} from \"a\""} {
		if onlyReexports(src) == nil {
			t.Errorf("accepted %q", src)
		}
	}
}
