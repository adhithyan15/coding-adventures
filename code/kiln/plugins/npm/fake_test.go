package npm

// An in-memory package and runner report, so that every rule of the verdict
// has a fast test.  The package has the shape of the pilot's.

import (
	"errors"
	"path"
	"sort"
	"strconv"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// fakeHost implements kp.Reader over a map.
type fakeHost struct {
	files map[string]string
	kinds map[string]kp.EntryKind // overrides for a path
}

func (f fakeHost) ReadFile(name string) ([]byte, error) {
	data, ok := f.files[name]
	if !ok || (f.kinds[name] != "" && f.kinds[name] != kp.File) {
		return nil, errors.New(name + ": cannot be read")
	}
	return []byte(data), nil
}

func (f fakeHost) Glob(pattern string) ([]string, error) {
	prefix := strings.TrimSuffix(pattern, "**")
	var out []string
	for name := range f.files {
		if strings.HasPrefix(name, prefix) {
			out = append(out, name)
		}
	}
	sort.Strings(out)
	return out, nil
}

func (f fakeHost) List(dir string) ([]kp.Entry, error) {
	seen := map[string]kp.EntryKind{}
	for name := range f.files {
		rest := name
		if dir != "." {
			var ok bool
			if rest, ok = strings.CutPrefix(name, dir+"/"); !ok {
				continue
			}
		}
		first, _, deeper := strings.Cut(rest, "/")
		kind := kp.Dir
		if !deeper {
			kind = kp.File
		}
		if k := f.kinds[path.Join(dir, first)]; k != "" {
			kind = k
		}
		seen[first] = kind
	}
	var out []kp.Entry
	for name, kind := range seen {
		out = append(out, kp.Entry{Name: name, Kind: kind})
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Name < out[j].Name })
	return out, nil
}

const barrelText = "/** The package.\n * Not code: console.log(1)\n */\n\n// re-export\nexport {\n  type Token,\n  compress,\n} from \"./lz77.js\";\n"

var names = []string{"RoundTrip > empty", "RoundTrip > single bytes"}

// goodLock is a lockfile as the package manager writes one.
const goodLock = `{"name":"@coding-adventures/lz77","lockfileVersion":3,"requires":true,"packages":{"":{"name":"x"},` +
	`"node_modules/typescript":{"version":"5.9.3","resolved":"https://registry.npmjs.org/typescript/-/typescript-5.9.3.tgz","integrity":"sha512-AAAA"}}}`

func newHost() fakeHost {
	return fakeHost{kinds: map[string]kp.EntryKind{}, files: map[string]string{
		"package.json":                  `{"name":"@coding-adventures/lz77","devDependencies":{"typescript":"^5"}}`,
		"package-lock.json":             goodLock,
		"tsconfig.json":                 `{"compilerOptions":{"strict":true},"files":["src/lz77.ts","src/index.ts"],"include":[]}`,
		"tsconfig.unit.json":            `{"compilerOptions":{"outDir":"dist-unit","rootDir":".","strict":true,"sourceMap":true},"files":["src/index.ts","src/lz77.ts","tests/lz77.test.ts","tests/hostile_headers.test.ts"],"include":[]}`,
		"src/index.ts":                  barrelText,
		"src/lz77.ts":                   "export const compress = 1;\n",
		"tests/lz77.test.ts":            "import { describe } from \"node:test\";\n",
		"tests/hostile_headers.test.ts": "// hostile\n",
	}}
}

func declared() []kp.Declared {
	manifest := []string{"package.json", "package-lock.json"}
	with := func(extra ...string) []string { return append(extra, manifest...) }
	return []kp.Declared{
		{Name: "build", Rule: ruleBuild, Inputs: with("src/index.ts", "src/lz77.ts", "tsconfig.json"), Uses: []string{"install"}, Outputs: []string{"dist/index.js", "dist/lz77.js"}},
		{Name: "install", Rule: ruleInstall, Inputs: manifest, Outputs: []string{"node_modules/**"}},
		{Name: "unit", Rule: ruleTest, Uses: []string{"install"}, Outputs: []string{"dist-unit/src/lz77.js"}, Tests: names,
			Inputs: with("src/index.ts", "src/lz77.ts", "tests/hostile_headers.test.ts", "tests/lz77.test.ts", "tsconfig.json", "tsconfig.unit.json")},
	}
}

// unit expands the fake package and returns its test action.
func unit(t *testing.T) kp.Action {
	t.Helper()
	frag, err := New().Expand(kp.Declaration{Actions: declared(), Files: roles()}, newHost())
	if err != nil {
		t.Fatal(err)
	}
	return frag.Actions[2]
}

// leaf is one test in a report.
type leaf struct{ suite, name, status, directive string }

// report writes TAP the way the runner does.
func tapOf(leaves []leaf) string {
	var b strings.Builder
	b.WriteString("TAP version 13\n# printed by a test: # skipped 0\n")
	suites := []string{}
	by := map[string][]leaf{}
	for _, l := range leaves {
		if _, ok := by[l.suite]; !ok {
			suites = append(suites, l.suite)
		}
		by[l.suite] = append(by[l.suite], l)
	}
	counts := map[string]int{}
	for i, s := range suites {
		b.WriteString("# Subtest: " + s + "\n")
		suiteOK := "ok"
		for j, l := range by[s] {
			status := "ok"
			if l.status != "" {
				status, suiteOK = l.status, l.status
				counts["fail"]++
			} else if l.directive == "" {
				counts["pass"]++
			} else {
				counts[strings.ToLower(l.directive)+map[string]string{"SKIP": "ped"}[l.directive]]++
			}
			counts["tests"]++
			line := "    " + status + " " + strconv.Itoa(j+1) + " - " + l.name
			if l.directive != "" {
				line += " # " + l.directive
			}
			b.WriteString(line + "\n      ---\n      duration_ms: 1\n      type: 'test'\n      ...\n")
		}
		b.WriteString("    1.." + strconv.Itoa(len(by[s])) + "\n")
		b.WriteString(suiteOK + " " + strconv.Itoa(i+1) + " - " + s + "\n  ---\n  type: 'suite'\n  ...\n")
	}
	b.WriteString("1.." + strconv.Itoa(len(suites)) + "\n")
	for _, c := range []string{"tests", "pass", "fail", "cancelled", "skipped", "todo"} {
		b.WriteString("# " + c + " " + strconv.Itoa(counts[c]) + "\n")
	}
	return b.String()
}

func good() []leaf {
	return []leaf{{suite: "RoundTrip", name: "empty"}, {suite: "RoundTrip", name: "single bytes"}}
}

// rec writes one coverage record.
func rec(file string, lf, lh, brf, brh int) string {
	n := strconv.Itoa
	return "SF:" + file + "\nDA:1,1\nBRF:" + n(brf) + "\nBRH:" + n(brh) + "\nLH:" + n(lh) + "\nLF:" + n(lf) + "\nFNF:0\nFNH:0\nend_of_record\n"
}

var goodRecords = "TN:\n" + rec("src/lz77.ts", 314, 314, 32, 31)

// judge runs the verdict on a run of the unit action.
func judge(t *testing.T, host fakeHost, tap, records string, change func(*kp.TestRunResult)) kp.Verdict {
	t.Helper()
	a := unit(t)
	// The core holds the tracked files and the declarations equal, so every
	// source on disk is an input.
	planted, _ := host.Glob("src/**")
	for _, f := range planted {
		if !contains(a.Inputs, f) && strings.HasSuffix(f, ".ts") {
			a.Inputs = append(a.Inputs, f)
		}
	}
	r := kp.TestRunResult{TAP: []byte(tap), LCOV: []byte(records)}
	compiledEmpty(&a, &r)
	if change != nil {
		change(&r)
	}
	v, err := New().Judge(a, r, host, host)
	if err != nil {
		t.Fatal(err)
	}
	return v
}

// refused requires a failing verdict with the code.
func refused(t *testing.T, v kp.Verdict, code string) {
	t.Helper()
	if v.Passed {
		t.Fatalf("passed, want %s", code)
	}
	for _, f := range v.Failures {
		if f.Code == code {
			return
		}
	}
	t.Fatalf("want %s, got %v", code, v.Failures)
}

// compiledEmpty gives the range judge something that always satisfies it, for
// the tests of the other rules: every source compiles to a module with no code,
// which one process loaded.  rangejudge_test.go plants the range faults.
func compiledEmpty(a *kp.Action, r *kp.TestRunResult) {
	r.WorkDir, r.Built = "/work", map[string][]byte{}
	var scripts []string
	a.BuiltFiles = nil
	for _, f := range a.Inputs {
		if !strings.HasPrefix(f, "src/") || !strings.HasSuffix(f, ".ts") || f == barrel {
			continue
		}
		js, sourceMap := builtPaths("dist-unit", f)
		a.BuiltFiles = append(a.BuiltFiles, js, sourceMap)
		text := "export {};\n" + mapDirective + path.Base(sourceMap) + "\n"
		r.Built[js] = []byte(text)
		r.Built[sourceMap] = []byte(`{"version":3,"sources":["` + strings.Repeat("../", strings.Count(sourceMap, "/")) + f + `"],"mappings":""}`)
		scripts = append(scripts, `{"url":"file:///work/`+js+`","functions":[{"functionName":"","ranges":[{"startOffset":0,"endOffset":`+
			strconv.Itoa(len(text))+`,"count":1}]}]}`)
	}
	r.Ranges = [][]byte{[]byte(`{"result":[` + strings.Join(scripts, ",") + `]}`)}
}
