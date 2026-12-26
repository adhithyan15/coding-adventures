package main

// End-to-end tests of `kiln pilot run` with the real runtime.
//
// Each negative control copies a small package into an empty directory, plants
// one fault, and requires a nonzero exit for the stated reason.  They need the
// pinned runtime and package manager on PATH.  If those are missing these
// tests FAIL: a check that cannot run must never read as a pass.

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"unicode/utf16"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilothost"
)

const leafPackage = "typescript/pilot-leaf"

// cachedRunner is the real runner with one shared download cache, so that the
// controls do not fetch the same two dependencies again and again.
type cachedRunner struct {
	pilot.Runner
	cache string
	// rewrite, when set, changes what a test step printed.
	rewrite func(pilot.Command, pilot.Output) pilot.Output
	// drop, when set, is an argument removed from every command.
	drop string
}

func (r cachedRunner) Run(ctx context.Context, c pilot.Command) (pilot.Output, error) {
	c.Env = append(c.Env, "npm_config_cache="+r.cache)
	if r.drop != "" {
		var argv []string
		for _, a := range c.Argv {
			if a != r.drop {
				argv = append(argv, a)
			}
		}
		c.Argv = argv
	}
	out, err := r.Runner.Run(ctx, c)
	if r.rewrite != nil {
		out = r.rewrite(c, out)
	}
	return out, err
}

// leafTests are the names the fixture declares.
var leafTests = []string{"leaf > knows the sign", "leaf > adds a list"}

func leafActions(tests []string, extra ...string) map[string]map[string]any {
	manifest := []string{"package.json", "package-lock.json"}
	with := func(files ...string) []string { return append(files, manifest...) }
	action := func(rule string, inputs, uses, outputs, tests []string) map[string]any {
		return map[string]any{"rule": rule, "inputs": inputs, "uses": uses, "outputs": outputs,
			"tests": tests, "removed_tests": []string{}, "why": "fixture"}
	}
	none := []string{}
	sources := append([]string{"src/index.ts", "src/leaf.ts"}, extra...)
	var built, compiled []string
	for _, f := range sources {
		name := strings.TrimSuffix(f, ".ts")
		built = append(built, "dist/"+strings.TrimPrefix(name, "src/")+".js")
		compiled = append(compiled, "dist-unit/"+name+".js", "dist-unit/"+name+".js.map")
	}
	for _, f := range built {
		built = append(built, strings.TrimSuffix(f, ".js")+".d.ts")
	}
	compiled = append(compiled, "dist-unit/tests/leaf.test.js", "dist-unit/tests/leaf.test.js.map")
	unit := append(append([]string{}, sources...), "tests/leaf.test.ts", "tsconfig.json", "tsconfig.unit.json")
	return map[string]map[string]any{
		"install": action("npm-ci", manifest, none, []string{"node_modules/**"}, none),
		"build":   action("ts-build", with(append(append([]string{}, sources...), "tsconfig.json")...), []string{"install"}, built, none),
		"unit":    action("ts-node-test", with(unit...), []string{"install"}, compiled, tests),
	}
}

// leafFiles is every file of the fixture, with its role.
var leafFiles = map[string]string{"README.md": "doc", "package.json": "config", "package-lock.json": "config",
	"tsconfig.json": "config", "tsconfig.unit.json": "config",
	"src/index.ts": "source", "src/leaf.ts": "source", "tests/leaf.test.ts": "test"}

// roles is leafFiles with changes.
func roles(more map[string]string) map[string]string {
	out := map[string]string{}
	for k, v := range leafFiles {
		out[k] = v
	}
	for k, v := range more {
		out[k] = v
	}
	return out
}

// writeChanges writes one shard, named after its own bytes.
func writeChanges(t *testing.T, dir, pkg string, changes []any) {
	t.Helper()
	data, err := json.Marshal(map[string]any{"schema": "kiln-change/1", "package": pkg, "note": "fixture", "changes": changes})
	if err != nil {
		t.Fatal(err)
	}
	h := sha256.Sum256(data)
	writeFixture(t, filepath.Join(dir, "CHANGELOG.d", "kiln-"+hex.EncodeToString(h[:])+".json"), string(data))
}

// tombstone removes a file the fixture's first shard declared.  The
// predecessor is that change's identity: the digest of its sorted-key JSON.
func (l leaf) tombstone(name string) {
	l.t.Helper()
	declared, err := json.Marshal(map[string]any{"key": "@file:" + name, "previous": []string{},
		"value": map[string]any{"role": leafFiles[name]}})
	if err != nil {
		l.t.Fatal(err)
	}
	h := sha256.Sum256(declared)
	writeChanges(l.t, l.dir, leafPackage, []any{map[string]any{"key": "@file:" + name,
		"previous": []string{hex.EncodeToString(h[:])}, "value": nil}})
}

// writeShard records actions the way a person's tool would: one file named
// after its own bytes.
func writeShard(t *testing.T, dir, pkg string, actions map[string]map[string]any, files map[string]string) {
	t.Helper()
	var changes []any
	for name, value := range actions {
		changes = append(changes, map[string]any{"key": "@actions:action:" + name, "previous": []string{}, "value": value})
	}
	for name, role := range files {
		changes = append(changes, map[string]any{"key": "@file:" + name, "previous": []string{},
			"value": map[string]any{"role": role}})
	}
	writeChanges(t, dir, pkg, changes)
}

func writeFixture(t *testing.T, path, data string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(data), 0o644); err != nil {
		t.Fatal(err)
	}
}

// copyTree copies a fixture, leaving out anything a developer's build made.
func copyTree(t *testing.T, from, to string) {
	t.Helper()
	err := filepath.WalkDir(from, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if n := d.Name(); n == "node_modules" || strings.HasPrefix(n, "dist") {
				return filepath.SkipDir
			}
			return nil
		}
		rel, err := filepath.Rel(from, p)
		if err != nil {
			return err
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		writeFixture(t, filepath.Join(to, rel), string(data))
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

// leaf is a fresh copy of the fixture as a repository.
type leaf struct {
	t         *testing.T
	root, dir string
}

func newLeaf(t *testing.T) leaf {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "code", "packages", "typescript", "pilot-leaf")
	copyTree(t, filepath.Join("testdata", "pilot-leaf"), dir)
	writeShard(t, dir, leafPackage, leafActions(leafTests), leafFiles)
	return leaf{t, root, dir}
}

func (l leaf) write(name, data string) {
	l.t.Helper()
	writeFixture(l.t, filepath.Join(l.dir, filepath.FromSlash(name)), data)
}

func (l leaf) replace(name, old, new string) {
	l.t.Helper()
	data, err := os.ReadFile(filepath.Join(l.dir, filepath.FromSlash(name)))
	if err != nil || !strings.Contains(string(data), old) {
		l.t.Fatalf("cannot plant in %s: %v", name, err)
	}
	l.write(name, strings.Replace(string(data), old, new, 1))
}

func (l leaf) append(name, more string) {
	l.t.Helper()
	data, err := os.ReadFile(filepath.Join(l.dir, filepath.FromSlash(name)))
	if err != nil {
		l.t.Fatal(err)
	}
	l.write(name, string(data)+more)
}

// redeclare replaces the fixture's log.
func (l leaf) redeclare(actions map[string]map[string]any, files map[string]string) {
	l.t.Helper()
	if err := os.RemoveAll(filepath.Join(l.dir, "CHANGELOG.d")); err != nil {
		l.t.Fatal(err)
	}
	writeShard(l.t, l.dir, leafPackage, actions, files)
}

// declareSource adds a source to the configurations and the log, properly.
func (l leaf) declareSource(name, text string) {
	l.t.Helper()
	l.write(name, text)
	for _, config := range []string{"tsconfig.json", "tsconfig.unit.json"} {
		l.replace(config, `"src/leaf.ts"`, `"src/leaf.ts", "`+name+`"`)
	}
	l.redeclare(leafActions(leafTests, name), roles(map[string]string{name: "source"}))
}

// runLeaf runs the command and returns its exit code and everything printed.
func runLeaf(t *testing.T, root, pkg string, packs []kp.Pack, rewrite func(pilot.Command, pilot.Output) pilot.Output, extra ...string) (int, string) {
	t.Helper()
	var out bytes.Buffer
	runner := cachedRunner{Runner: pilothost.NewRunner(), cache: sharedCache(t), rewrite: rewrite}
	args := append([]string{"run", pkg, "--no-skip", "--root", root}, extra...)
	code := runPilotWith(args, &out, &out, packs, runner)
	return code, out.String()
}

var pilotCache string

// sharedCache is one download cache for a test and its subtests, removed when
// that test ends.
func sharedCache(t *testing.T) string {
	t.Helper()
	if pilotCache == "" {
		pilotCache = t.TempDir()
		t.Cleanup(func() { pilotCache = "" })
	}
	return pilotCache
}

func TestPilotFixturePasses(t *testing.T) {
	l := newLeaf(t)
	report := filepath.Join(t.TempDir(), "report.json")
	code, out := runLeaf(t, l.root, leafPackage, pilotPacks(), nil, "--report", report)
	if code != 0 {
		t.Fatalf("exit %d\n%s", code, out)
	}
	data, err := os.ReadFile(report)
	if err != nil {
		t.Fatal(err)
	}
	var r pilot.Report
	if err := json.Unmarshal(data, &r); err != nil {
		t.Fatal(err)
	}
	if !r.Passed || len(r.Actions) != 3 || r.Schema != pilot.ReportSchema {
		t.Fatalf("%s", data)
	}
	for _, a := range r.Actions {
		if a.Status != pilot.Passed || len(a.Inputs) == 0 {
			t.Errorf("%s: %s, %d inputs", a.Name, a.Status, len(a.Inputs))
		}
		for name := range a.Inputs {
			if strings.HasSuffix(name, "README.md") || strings.Contains(name, "node_modules") {
				t.Errorf("%s: %s was staged as an input", a.Name, name)
			}
		}
	}
}

// The acceptance run of KILN22 slice 1: the pilot package itself, from the
// repository this test is in.
func TestPilotRunsThePilotPackage(t *testing.T) {
	root, err := filepath.Abs("../../../..")
	if err != nil {
		t.Fatal(err)
	}
	code, out := runLeaf(t, root, "typescript/lz77", pilotPacks(), nil)
	if code != 0 {
		t.Fatalf("exit %d\n%s", code, out)
	}
}

func TestPilotNegativeControls(t *testing.T) {
	sharedCache(t)
	const testFile = "tests/leaf.test.ts"
	cases := []struct {
		name  string
		want  string
		plant func(leaf)
	}{
		{"a failing test", "test-failed", func(l leaf) { l.replace(testFile, "total([1, 2, 3]), 6", "total([1, 2, 3]), 7") }},
		{"a type error", "exit-status", func(l leaf) { l.append("src/leaf.ts", "export const wrong: number = \"text\";\n") }},
		{"line coverage below 95%", "line-coverage", func(l leaf) {
			l.append("src/leaf.ts", "export function unused(): number {\n  let a = 1;\n  a += 2;\n  a += 3;\n  a += 4;\n  return a;\n}\n")
		}},
		{"branch coverage below 95%", "branch-coverage", func(l leaf) {
			l.append("src/leaf.ts", "export function pick(n: number): number {\n  return n === 0 ? 0 : n === 1 ? 1 : n === 2 ? 2 : n === 3 ? 3 : n === 4 ? 4 : 5;\n}\n")
			l.replace(testFile, "import { sign, total }", "import { sign, total, pick }")
			l.replace(testFile, "assert.equal(total", "assert.equal(pick(0), 0);\n    assert.equal(total")
		}},
		{"a source missing from coverage", "source-not-measured", func(l leaf) { l.declareSource("src/other.ts", "export const other = 1;\n") }},
		{"no measured file loaded", "unparseable-coverage", func(l leaf) {
			l.write(testFile, "import { describe, test as it } from \"node:test\";\ndescribe(\"leaf\", () => {\n  it(\"knows the sign\", () => {});\n  it(\"adds a list\", () => {});\n});\n")
		}},
		{"a file with no tests", "file-level-result", func(l leaf) { l.write(testFile, "export {};\n") }},
		{"only skip and todo tests", "forbidden-in-test", func(l leaf) {
			l.replace(testFile, "it(\"knows the sign\"", "it.skip(\"knows the sign\"")
			l.replace(testFile, "it(\"adds a list\"", "it.todo(\"adds a list\"")
		}},
		{"process.exit(0) in the first test", "test-missing", func(l leaf) {
			l.replace(testFile, "assert.deepEqual(", "process.exit(0);\n    assert.deepEqual(")
		}},
		{"a node:coverage comment", "coverage-comment", func(l leaf) { l.append("src/leaf.ts", "/* node:coverage disable */\n") }},
		{"a test that writes to a staged input", "staged-input-changed", func(l leaf) {
			l.replace(testFile, "import assert", "import { appendFileSync } from \"node:fs\";\nimport assert")
			l.replace(testFile, "assert.deepEqual(", "appendFileSync(\"src/leaf.ts\", \"\\n\");\n    assert.deepEqual(")
		}},
		{"a test that writes a new file", "undeclared-output", func(l leaf) {
			l.replace(testFile, "import assert", "import { writeFileSync } from \"node:fs\";\nimport assert")
			l.replace(testFile, "assert.deepEqual(", "writeFileSync(\"left-behind\", \"x\");\n    assert.deepEqual(")
		}},
		{"a test that reads README.md", "test-failed", func(l leaf) {
			l.replace(testFile, "import assert", "import { readFileSync } from \"node:fs\";\nimport assert")
			l.replace(testFile, "assert.deepEqual(", "readFileSync(\"README.md\");\n    assert.deepEqual(")
		}},
		{"an orphan in a source subfolder", "undeclared-file: src/sub/orphan.ts", func(l leaf) { l.write("src/sub/orphan.ts", "export const o = 1;\n") }},
		{"a declared file that is gone", "declared-file-missing", func(l leaf) {
			if err := os.Remove(filepath.Join(l.dir, "README.md")); err != nil {
				l.t.Fatal(err)
			}
		}},
		{"a tombstoned file that is still there", "tombstoned-file-present: README.md", func(l leaf) { l.tombstone("README.md") }},
		{"one file more for the compiler", "compile-list-mismatch", func(l leaf) {
			l.replace("tsconfig.json", `"src/leaf.ts"`, `"src/leaf.ts", "src/extra.ts"`)
		}},
		{"one file less for the compiler", "compile-list-mismatch", func(l leaf) {
			l.replace("tsconfig.json", `"src/index.ts",`, "")
		}},
		{"a non-empty include", "compile-list-mismatch", func(l leaf) {
			l.replace("tsconfig.json", `"include": []`, `"include": ["src"]`)
		}},
		{"a pattern in a configuration no action compiles", "compile-list-mismatch", func(l leaf) {
			l.write("tsconfig.test.json", `{"extends": "./tsconfig.json", "include": ["tests/**/*.ts"]}`)
			l.redeclare(leafActions(leafTests), roles(map[string]string{"tsconfig.test.json": "config"}))
		}},
		{"shipped code outside src", "a file has the role source if and only if it is under src/", func(l leaf) {
			l.write("lib/impl.ts", "export const hidden = (n: number): number => n;\n")
			for _, config := range []string{"tsconfig.json", "tsconfig.unit.json"} {
				l.replace(config, `"src/leaf.ts"`, `"src/leaf.ts", "lib/impl.ts"`)
			}
			l.replace("tsconfig.json", `"rootDir": "src"`, `"rootDir": "."`)
			l.append("src/index.ts", "export * from \"../lib/impl.js\";\n")
			actions := leafActions(leafTests)
			for _, name := range []string{"build", "unit"} {
				actions[name]["inputs"] = append(actions[name]["inputs"].([]string), "lib/impl.ts")
			}
			l.redeclare(actions, roles(map[string]string{"lib/impl.ts": "source"}))
		}},
		{"an include hidden behind another spelling", "Include", func(l leaf) {
			l.replace("tsconfig.json", `"include": []`, `"include": ["src"], "Include": []`)
		}},
		{"a package from another registry", "lockfile-unenforceable", func(l leaf) {
			l.replace("package-lock.json", "https://registry.npmjs.org/typescript/", "https://example.invalid/typescript/")
		}},
		// The security review's reproduction: with the compiler writing no map,
		// the source's own map is used, and a function that never ran counts as
		// covered.  It passed at 100% lines and branches.
		{"a hand-written map and no compiler map", `"sourceMap": true`, func(l leaf) {
			l.append("src/leaf.ts", forgedCoverage())
			l.replace("tsconfig.unit.json", "    \"sourceMap\": true,\n", "")
			actions := leafActions(leafTests)
			var outputs []string
			for _, o := range actions["unit"]["outputs"].([]string) {
				if !strings.HasSuffix(o, ".map") {
					outputs = append(outputs, o)
				}
			}
			actions["unit"]["outputs"] = outputs
			l.redeclare(actions, leafFiles)
		}},
		{"a hand-written map", "source-map-comment", func(l leaf) { l.append("src/leaf.ts", forgedCoverage()) }},
		// The third review's reproductions.  The compiler ends a line at these
		// and the coverage reader does not, so the source map's line numbers
		// point past what the reader marks: a function of 200 lines that never
		// ran counted as covered.
		{"line separators hiding a function", "source-text-encoding", func(l leaf) { l.append("src/leaf.ts", hiddenFunction("\u2028")) }},
		{"lone carriage returns hiding a function", "source-text-encoding", func(l leaf) { l.append("src/leaf.ts", hiddenFunction("\r")) }},
		// The compiler reads UTF-16; a check that looks for bytes does not.
		{"a UTF-16 source that turns type checking off", "source-text-encoding", func(l leaf) {
			data, err := os.ReadFile(filepath.Join(l.dir, "src", "leaf.ts"))
			if err != nil {
				l.t.Fatal(err)
			}
			text := "// @ts-nocheck\n" + string(data) + "export const wrong: number = \"text\";\n"
			wide := []byte{0xff, 0xfe}
			for _, unit := range utf16.Encode([]rune(text)) {
				wide = append(wide, byte(unit), byte(unit>>8))
			}
			l.write("src/leaf.ts", string(wide))
		}},
		// The fourth review's reproduction: lines are counted, so a function on
		// one line that nothing calls cost no line and added no branch.
		{"an uncalled function on its own line", "function-coverage: src/leaf.ts: never called: neverRan", func(l leaf) {
			l.append("src/leaf.ts", oneLineFunction()+"\n")
		}},
		{"an uncalled function after a line that runs", "function-coverage: src/leaf.ts: never called: neverRan", func(l leaf) {
			l.replace("src/leaf.ts", "  return sum;\n}", "  return sum;\n} "+oneLineFunction())
		}},
		// The runner leaves a script's first range out of its function counts,
		// taking it for the module's own.
		{"an uncalled function first in its file", "function-coverage: src/leaf.ts: never called: neverRan", func(l leaf) {
			l.replace("src/leaf.ts", "// A few branches", oneLineFunction()+"\n// A few branches")
		}},
		{"an import of a file that is not an input", "Cannot find module '../../shared.js'", func(l leaf) {
			l.write("../shared.ts", "export const shared = 1;\n")
			l.append("src/leaf.ts", "export { shared } from \"../../shared.js\";\n")
		}},
		{"an output written but not listed", "undeclared-output", func(l leaf) {
			actions := leafActions(leafTests)
			built := actions["build"]["outputs"].([]string)
			actions["build"]["outputs"] = built[:len(built)-1]
			l.redeclare(actions, leafFiles)
		}},
		{"a declared output that is not made", "declared-output-missing", func(l leaf) {
			actions := leafActions(leafTests)
			actions["build"]["outputs"] = append(actions["build"]["outputs"].([]string), "dist/nothing.js")
			l.redeclare(actions, leafFiles)
		}},
		{"a test that was not declared", "test-undeclared", func(l leaf) {
			l.replace(testFile, "  it(\"adds", "  it(\"new\", () => {});\n\n  it(\"adds")
		}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			l := newLeaf(t)
			c.plant(l)
			code, out := runLeaf(t, l.root, leafPackage, pilotPacks(), nil)
			if code == 0 || !strings.Contains(out, c.want) {
				t.Fatalf("exit %d, want nonzero with %q\n%s", code, c.want, out)
			}
			t.Logf("exit %d: %s", code, firstLine(out, c.want))
		})
	}
}

// forgedCoverage is a function that nothing calls, followed by a source map
// that says the whole compiled file is one line that ran.
func forgedCoverage() string {
	body := "export function neverRan(x: number): number {\n" + strings.Repeat("  x += 1;\n", 60) + "  return x;\n}\n"
	m := `{"version":3,"sources":["../../src/leaf.ts"],"sourcesContent":["export {};\n"],"names":[],"mappings":"AAAA;AAAU` +
		strings.Repeat(";AAAA", 3000) + `"}`
	return body + "//# sourceMappingURL=data:application/json;base64," + base64.StdEncoding.EncodeToString([]byte(m)) + "\n"
}

// oneLineFunction is 200 branches that nothing calls, written as one line.
func oneLineFunction() string {
	return "export function neverRan(x: number): number { " +
		strings.Repeat("if (x > 0) { x += 1; } else { x += 2; } ", 200) + "return x; }"
}

// hiddenFunction is a function of 200 lines that nothing calls, after a type
// (which the compiler erases) holding many of one line terminator, and before
// blank lines enough that the shifted line numbers still fall inside the file.
func hiddenFunction(terminator string) string {
	return "export type Gap = /*" + strings.Repeat(terminator, 1000) + "*/ number;\nexport function neverRan(x: number): number {\n" +
		strings.Repeat("  x += 1;\n", 200) + "  return x;\n}\n" + strings.Repeat("\n", 10000)
}

func firstLine(out, want string) string {
	for _, line := range strings.Split(out, "\n") {
		if strings.Contains(line, want) {
			return strings.TrimSpace(line)
		}
	}
	return ""
}

func TestPilotUnparseableOutputFails(t *testing.T) {
	l := newLeaf(t)
	code, out := runLeaf(t, l.root, leafPackage, pilotPacks(), func(c pilot.Command, o pilot.Output) pilot.Output {
		if c.Action == "unit" && bytes.HasPrefix(o.Stdout, []byte("TAP version 13")) {
			o.Stdout = []byte("all 2 tests passed, coverage 100%\n")
		}
		return o
	})
	if code == 0 || !strings.Contains(out, "unparseable-output") {
		t.Fatalf("exit %d\n%s", code, out)
	}
}

type secondPack struct{ kp.Pack }

func TestPilotSecondClaimingPackFails(t *testing.T) {
	l := newLeaf(t)
	packs := append(pilotPacks(), secondPack{pilotPacks()[0]})
	code, out := runLeaf(t, l.root, leafPackage, packs, nil)
	if code == 0 || !strings.Contains(out, "more than one pack claims") {
		t.Fatalf("exit %d\n%s", code, out)
	}
}

// A dependency installed from a sibling directory: its own fetch and build
// actions run first and the package's tests use what they produced.
func TestPilotSiblingDependency(t *testing.T) {
	l := newLeaf(t)
	copyTree(t, filepath.Join("testdata", "pilot-helper"), filepath.Join(l.dir, "..", "pilot-helper"))
	copyTree(t, filepath.Join("testdata", "pilot-leaf-dep"), l.dir)
	if err := os.RemoveAll(filepath.Join(l.dir, "CHANGELOG.d")); err != nil {
		t.Fatal(err)
	}
	actions := leafActions(leafTests)
	helper := func(f string) string { return "../pilot-helper/" + f }
	manifest := []string{helper("package.json"), helper("package-lock.json")}
	actions["install"]["inputs"] = []string{"package.json", "package-lock.json", helper("package.json")}
	for _, name := range []string{"build", "unit"} {
		actions[name]["inputs"] = append(actions[name]["inputs"].([]string), helper("package.json"))
	}
	actions["unit"]["uses"] = []string{"install", "dep:pilot-helper"}
	actions["install:pilot-helper"] = map[string]any{"rule": "npm-ci", "inputs": manifest, "uses": []string{},
		"outputs": []string{helper("node_modules/**")}, "tests": []string{}, "removed_tests": []string{}, "why": "fixture"}
	actions["dep:pilot-helper"] = map[string]any{"rule": "ts-build",
		"inputs":  append([]string{helper("tsconfig.json")}, manifest...),
		"uses":    []string{"install:pilot-helper"},
		"outputs": []string{helper("dist/index.js"), helper("dist/index.d.ts")},
		"tests":   []string{}, "removed_tests": []string{}, "why": "fixture"}
	writeShard(t, l.dir, leafPackage, actions, roles(map[string]string{"tests/leaf.test.ts": "test"}))
	code, out := runLeaf(t, l.root, leafPackage, pilotPacks(), nil)
	if code != 0 {
		t.Fatalf("exit %d\n%s", code, out)
	}
}

func TestPilotUsageAndRefusals(t *testing.T) {
	for _, args := range [][]string{{}, {"run"}, {"walk", "a/b"}, {"run", "a/b", "--bogus"}, {"run", "a/b"}} {
		var out bytes.Buffer
		if code := run(append([]string{"pilot"}, args...), &out, &out); code != 2 {
			t.Errorf("%q: exit %d\n%s", args, code, out.String())
		}
	}
	var out bytes.Buffer
	if code := run([]string{"pilot", "run", "../escape", "--no-skip"}, &out, &out); code != 1 {
		t.Errorf("exit %d\n%s", code, out.String())
	}
}

// Either include pattern alone gives an empty coverage report that the runtime
// passes at 100%.  Removing one must be refused.
func TestPilotEitherIncludeRemovedFails(t *testing.T) {
	sharedCache(t)
	for _, include := range []string{"--test-coverage-include=dist-unit/src/**", "--test-coverage-include=src/**/*.ts"} {
		l := newLeaf(t)
		var out bytes.Buffer
		runner := cachedRunner{Runner: pilothost.NewRunner(), cache: sharedCache(t), drop: include}
		code := runPilotWith([]string{"run", leafPackage, "--no-skip", "--root", l.root}, &out, &out, pilotPacks(), runner)
		if code == 0 || !strings.Contains(out.String(), "unparseable-coverage") {
			t.Errorf("without %s: exit %d\n%s", include, code, out.String())
		}
	}
}

// Head code's output reaches this log, so no line may start a CI command, forge
// a second line or reorder what a reader sees.
func TestPilotConsoleEscapes(t *testing.T) {
	var out, problems bytes.Buffer
	c := console{&out, &problems}
	if err := c.Info("::error::x\r\nok 1 \\ ##[group] \x1b[31m\u2028\u202e"); err != nil {
		t.Fatal(err)
	}
	want := "kiln pilot: ::error::x\\u000d\\u000aok 1 \\\\ #\\u0023[group] \\u001b[31m\\u2028\\u202e\n"
	if out.String() != want {
		t.Errorf("%q", out.String())
	}
	if err := c.Problem(strings.Repeat("é", maxLine)); err != nil {
		t.Fatal(err)
	}
	if got := problems.String(); !strings.HasPrefix(got, "kiln pilot problem: é") || !strings.HasSuffix(got, " [truncated]\n") || len(got) > maxLine+64 {
		t.Error(len(got))
	}
}

func TestPilotReportThatCannotBeWritten(t *testing.T) {
	l := newLeaf(t)
	code, out := runLeaf(t, l.root, leafPackage, pilotPacks(), nil, "--report", l.root)
	if code != 1 {
		t.Fatalf("exit %d\n%s", code, out)
	}
}

// A repository that cannot be looked at is not a plain folder, which would
// count every file in it.
func TestPilotFolderModeOnlyWhenThereIsNoRepository(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symbolic links need a privilege on Windows")
	}
	// A link to itself cannot be looked through; a link to nothing looks like
	// an absent repository to anything that follows it.
	for _, target := range []string{".git", "nowhere"} {
		l := newLeaf(t)
		if err := os.Symlink(target, filepath.Join(l.root, ".git")); err != nil {
			t.Fatal(err)
		}
		code, out := runLeaf(t, l.root, leafPackage, pilotPacks(), nil)
		if code != 1 || strings.Contains(out, "passed") {
			t.Fatalf("%s: exit %d\n%s", target, code, out)
		}
	}
}

// No report is better than an old one, and the report's path is never written
// through a link.
func TestPilotReportIsReplacedNotFollowed(t *testing.T) {
	dir := t.TempDir()
	report := filepath.Join(dir, "report.json")
	writeFixture(t, report, `{"passed":true}`)
	code, _ := runLeaf(t, t.TempDir(), "typescript/absent", pilotPacks(), nil, "--report", report)
	if _, err := os.Lstat(report); code != 1 || !errors.Is(err, fs.ErrNotExist) {
		t.Fatal("an old report survived a run that made none", code, err)
	}
	if runtime.GOOS == "windows" {
		return
	}
	other := filepath.Join(dir, "other")
	writeFixture(t, other, "untouched")
	if err := os.Symlink(other, report); err != nil {
		t.Fatal(err)
	}
	l := newLeaf(t)
	if code, out := runLeaf(t, l.root, leafPackage, pilotPacks(), nil, "--report", report); code != 0 {
		t.Fatalf("exit %d\n%s", code, out)
	}
	data, err := os.ReadFile(other)
	info, lerr := os.Lstat(report)
	if err != nil || lerr != nil || string(data) != "untouched" || !info.Mode().IsRegular() {
		t.Fatal(string(data), err, lerr)
	}
	written, _ := os.ReadFile(report)
	if !bytes.Contains(written, []byte(`"files": "folder"`)) || !bytes.Contains(written, []byte(`"network_isolation": "not-enforced"`)) {
		t.Errorf("%s", written)
	}
}

// The report is renamed into place: a link put at its path while the run was
// going is replaced, not written through.
func TestPilotReportIsNotWrittenThroughALink(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symbolic links need a privilege on Windows")
	}
	dir := t.TempDir()
	other, report := filepath.Join(dir, "other"), filepath.Join(dir, "report")
	writeFixture(t, other, "untouched")
	if err := os.Symlink(other, report); err != nil {
		t.Fatal(err)
	}
	if err := writeReport(report, []byte("new")); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(other); err != nil || string(data) != "untouched" {
		t.Fatal(string(data), err)
	}
	if err := writeReport(filepath.Join(dir, "absent", "r"), nil); err == nil {
		t.Fatal("wrote into a directory that is not there")
	}
}
