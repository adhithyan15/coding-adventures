package npm

// Planted controls for the faults the security review of slice 1d found.
// Each one passed, or was accepted, before its fix.

import (
	"strconv"
	"strings"
	"testing"
	"time"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// expand plans the fake package after a change.
func expand(change func(h fakeHost, d []kp.Declared, r map[string]string)) error {
	h, d, r := newHost(), declared(), roles()
	change(h, d, r)
	_, err := New().Expand(kp.Declaration{Actions: d, Files: r}, h)
	return err
}

// compiled adds a file to the package and to everything that lists what is
// compiled, so that only the rule under test can object.
func compiled(h fakeHost, d []kp.Declared, r map[string]string, name, role string, build bool) {
	h.files[name] = "export const x = 1;\n"
	r[name] = role
	add := func(config string) {
		h.files[config] = strings.Replace(h.files[config], `"files":[`, `"files":["`+name+`",`, 1)
	}
	d[2].Inputs = append(d[2].Inputs, name)
	add("tsconfig.unit.json")
	if build {
		d[0].Inputs = append(d[0].Inputs, name)
		add("tsconfig.json")
	}
}

func TestShippedSourceIsUnderSrc(t *testing.T) {
	if err := expand(func(fakeHost, []kp.Declared, map[string]string) {}); err != nil {
		t.Fatal(err)
	}
	for name, plant := range map[string]func(h fakeHost, d []kp.Declared, r map[string]string){
		"a source outside src": func(h fakeHost, d []kp.Declared, r map[string]string) {
			compiled(h, d, r, "lib/impl.ts", "source", true)
		},
		"a test outside tests": func(h fakeHost, d []kp.Declared, r map[string]string) {
			compiled(h, d, r, "checks/helper.ts", "test", false)
		},
		"code with another role built": func(h fakeHost, d []kp.Declared, r map[string]string) {
			compiled(h, d, r, "lib/impl.ts", "doc", true)
		},
		"a script staged for the tests": func(h fakeHost, d []kp.Declared, r map[string]string) {
			h.files["lib/impl.js"], r["lib/impl.js"] = "export const x = 1;\n", "doc"
			d[2].Inputs = append(d[2].Inputs, "lib/impl.js")
		},
		"a script from outside the package": func(h fakeHost, d []kp.Declared, r map[string]string) {
			d[2].Inputs = append(d[2].Inputs, "../other/impl.js")
		},
		"a source the tests do not stage": func(h fakeHost, d []kp.Declared, r map[string]string) {
			h.files["src/late.ts"], r["src/late.ts"] = "export const x = 1;\n", "source"
			d[0].Inputs = append(d[0].Inputs, "src/late.ts")
			h.files["tsconfig.json"] = strings.Replace(h.files["tsconfig.json"], `"files":[`, `"files":["src/late.ts",`, 1)
		},
	} {
		if err := expand(plant); err == nil {
			t.Error("expanded with " + name)
		}
	}
}

func TestSourceCannotReachOutOfSrc(t *testing.T) {
	for name, text := range map[string]string{
		"a barrel going up":      `export * from "../lib/impl.js";`,
		"a barrel going around":  `export * from "./a/../../lib/impl.js";`,
		"a barrel going away":    `export * from "some-package";`,
		"a barrel from the root": `export * from "/abs/impl.js";`,
	} {
		if err := onlyReexports(text); err == nil {
			t.Error("accepted " + name)
		}
	}
	for name, text := range map[string]string{
		"an import":            "import { x } from \"../lib/impl.js\";\n",
		"a bare import":        "import '../lib/impl.js';\n",
		"a re-export":          "export * from \"./../lib/impl.js\";\n",
		"a dynamic import":     "await import(`../lib/impl.js`);\n",
		"a require":            "const x = require(\"..\");\n",
		"an escaped specifier": "import \"\\x2e\\u002e/lib/impl.js\";\n",
		"a computed import":    "await import(\".\" + \"./lib/impl.js\");\n",
		"a variable import":    "await import(where);\n",
		"a reference":          "/// <reference path=\"../lib/impl.d.ts\" />\n",
		"an import type":       "let x: import(\"../lib/impl.js\").T;\n",
	} {
		h := newHost()
		h.files["src/lz77.ts"] += text
		refused(t, judge(t, h, tapOf(good()), goodRecords, nil), "import-leaves-src")
		_ = name
	}
	h := newHost()
	h.files["src/lz77.ts"] += "import \"./index.js\";\nconst s = \"a..b\".split(\".\"); // it's \"..\"-free: x.\n"
	h.files["src/lz77.ts"] = strings.Replace(h.files["src/lz77.ts"], `it's "..`, "it is \".", 1)
	if v := judge(t, h, tapOf(good()), goodRecords, nil); !v.Passed {
		t.Error(v.Failures)
	}
}

func TestCoverageIsOfTheDeclaredSources(t *testing.T) {
	v := judge(t, newHost(), tapOf(good()), goodRecords+rec("lib/impl.ts", 1, 1, 1, 1), nil)
	refused(t, v, "measured-not-declared")
}

// The tools honour only the exact key; a reader that ignores case would check
// one thing while they do another.
func TestKeysAreExact(t *testing.T) {
	set := func(file, old, new string) func(h fakeHost, d []kp.Declared, r map[string]string) {
		return func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			if !strings.Contains(h.files[file], old) {
				panic("cannot plant " + old)
			}
			h.files[file] = strings.Replace(h.files[file], old, new, 1)
		}
	}
	for name, plant := range map[string]func(h fakeHost, d []kp.Declared, r map[string]string){
		// The tools read "include"; the second spelling would hide it.
		"Include":                   set("tsconfig.json", `"include":[]`, `"include":["src"],"Include":[]`),
		"Files":                     set("tsconfig.json", `"include":[]`, `"include":[],"Files":["src/lz77.ts","src/index.ts"]`),
		"Extends":                   set("tsconfig.json", `"include":[]`, `"include":[],"Extends":"./other.json"`),
		"CompilerOptions":           set("tsconfig.unit.json", `"files"`, `"CompilerOptions":{"outDir":"dist-unit","rootDir":".","strict":true},"files"`),
		"OutDir":                    set("tsconfig.unit.json", `"outDir"`, `"OutDir":"x","outDir"`),
		"DevDependencies":           set("package.json", `"devDependencies"`, `"DevDependencies":{},"devDependencies"`),
		"a duplicate key":           set("tsconfig.json", `"include":[]`, `"include":["src"],"include":[]`),
		"a deep duplicate":          set("package.json", `{"typescript":"^5"}`, `{"typescript":"^5","typescript":"^4"}`),
		"an unknown key":            set("tsconfig.json", `"include":[]`, `"include":[],"watchOptions":{}`),
		"a manifest that is a list": set("package.json", `{"name"`, `[{"name"`),
		"a lockfile key":            set("package-lock.json", `"packages"`, `"Packages":{},"packages"`),
		"noCheck":                   set("tsconfig.json", `"strict":true`, `"strict":true,"noCheck":true`),
		"not strict":                set("tsconfig.json", `"strict":true`, `"strict":false`),
		"strict not said":           set("tsconfig.json", `"strict":true`, `"skipLibCheck":true`),
		"part not strict":           set("tsconfig.json", `"strict":true`, `"strict":true,"noImplicitAny":false`),
		"allowJs":                   set("tsconfig.json", `"strict":true`, `"strict":true,"allowJs":true`),
		"paths":                     set("tsconfig.json", `"strict":true`, `"strict":true,"paths":{}`),
	} {
		if err := expand(plant); err == nil {
			t.Error("expanded with " + name)
		}
	}
}

func TestOutDirIsAPlainDirectory(t *testing.T) {
	for _, out := range []string{"-p", "/tmp/x", "a/../b", ".hidden", "a b", "a*", "src", "tests/out"} {
		err := expand(func(h fakeHost, d []kp.Declared, _ map[string]string) {
			h.files["tsconfig.unit.json"] = strings.Replace(h.files["tsconfig.unit.json"], "dist-unit", out, 1)
			d[2].Outputs = []string{out + "/src/lz77.js"}
		})
		if err == nil {
			t.Error("accepted " + out)
		}
	}
}

func TestInstallTakesOnlyTheLockedRegistry(t *testing.T) {
	const entry = `"resolved":"https://registry.npmjs.org/typescript/-/typescript-5.9.3.tgz","integrity":"sha512-AAAA"`
	lock := func(new string) func(h fakeHost, d []kp.Declared, r map[string]string) {
		return func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			h.files["package-lock.json"] = strings.Replace(h.files["package-lock.json"], entry, new, 1)
		}
	}
	input := func(name string) func(h fakeHost, d []kp.Declared, r map[string]string) {
		return func(h fakeHost, d []kp.Declared, r map[string]string) {
			h.files[name], r[name] = "x", "config"
			d[1].Inputs = append(d[1].Inputs, name)
		}
	}
	for name, plant := range map[string]func(h fakeHost, d []kp.Declared, r map[string]string){
		"an rc file staged":   input(".npmrc"),
		"an rc file at all":   func(_ fakeHost, _ []kp.Declared, r map[string]string) { r[".npmrc"] = "config" },
		"a shrinkwrap":        input("npm-shrinkwrap.json"),
		"any other input":     input("notes.txt"),
		"another registry":    lock(`"resolved":"https://evil.example/t.tgz","integrity":"sha512-AAAA"`),
		"a git source":        lock(`"resolved":"git+ssh://git@github.com/x/y.git","integrity":"sha512-AAAA"`),
		"no address":          lock(`"integrity":"sha512-AAAA"`),
		"no integrity":        lock(`"resolved":"https://registry.npmjs.org/t.tgz"`),
		"a weak integrity":    lock(`"resolved":"https://registry.npmjs.org/t.tgz","integrity":"sha1-AAAA"`),
		"a second hash":       lock(`"resolved":"https://registry.npmjs.org/t.tgz","integrity":"sha512-AAAA sha1-BBBB"`),
		"a link elsewhere":    lock(`"resolved":"../evil","link":true`),
		"a link off the tree": lock(`"resolved":"/etc","link":true`),
		"an old lockfile": func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			h.files["package-lock.json"] = strings.Replace(h.files["package-lock.json"], `"lockfileVersion":3`, `"lockfileVersion":1`, 1)
		},
	} {
		if err := expand(plant); err == nil {
			t.Error("expanded with " + name)
		}
	}
	frag, err := New().Expand(kp.Declaration{Actions: declared(), Files: roles()}, newHost())
	if err != nil || !contains(frag.Actions[1].Argv[0], "--registry=https://registry.npmjs.org/") {
		t.Error(frag.Actions, err)
	}
}

// A method name is printed into the coverage file as it is, so a newline in
// one can write lines of its own.  The runner prints the name twice, in its FN
// line and again in its FNDA line.  Whatever it writes must not read as a pass.
func TestForgedCoverageRecordsFailClosed(t *testing.T) {
	const full = "LF:1\nLH:1\nBRF:1\nBRH:1\nFNF:1\nFNH:1"
	for name, method := range map[string]string{
		"a whole record":   "x\nend_of_record\n" + rec("src/lz77.ts", 1, 1, 1, 1),
		"a new file":       "x\nSF:src/lz77.ts",
		"counts":           "x\n" + full,
		"an early close":   "x\nend_of_record",
		"another file":     "x\n" + full + "\nend_of_record\nSF:src/other.ts",
		"into the barrel":  "x\n" + full + "\nend_of_record\nSF:src/index.ts",
		"a type-only file": "x\n" + full + "\nend_of_record\nSF:src/types.ts",
	} {
		records := "SF:src/lz77.ts\nFN:1," + method + "\nFNDA:1," + method + "\nFNF:1\nFNH:1\nBRF:32\nBRH:0\nLH:0\nLF:314\nend_of_record\n"
		if v := judge(t, newHost(), tapOf(good()), records, nil); v.Passed {
			t.Error("passed with " + name)
		}
	}
}

// Numbering siblings costs the same for the hundred thousandth result as for
// the first.
func TestManyResultsAreReadInLinearTime(t *testing.T) {
	const n = 300000
	var b strings.Builder
	b.WriteString("TAP version 13\n")
	for i := 1; i <= n; i++ {
		b.WriteString("ok " + strconv.Itoa(i) + " - t\n")
	}
	b.WriteString("1.." + strconv.Itoa(n) + "\n")
	start := time.Now()
	if rep, err := parseReport(b.String()); err != nil || len(rep.top) != n {
		t.Fatal(err)
	}
	if took := time.Since(start); took > 10*time.Second {
		t.Fatal(took)
	}
}

// Every shape the strict readers do not understand is refused, not skipped.
func TestStrictReadersRefuseOtherShapes(t *testing.T) {
	for _, text := range []string{`[]`, `{} {}`, `{"a":1,`, `{"files":"x"}`, `{"files":[1]}`, `{"include":"src"}`,
		`{"extends":["a"]}`, `{"compilerOptions":[]}`, `{"compilerOptions":{"outDir":1}}`,
		strings.Repeat(`{"a":`, 40) + "1" + strings.Repeat("}", 40)} {
		if _, err := parseConfig(fakeHost{files: map[string]string{"c": text}}, "c"); err == nil {
			t.Error("read " + text)
		}
	}
	for _, text := range []string{`{"dependencies":[]}`, `{"dependencies":{"a":1}}`, `{"devDependencies":{"a":1}}`} {
		if _, err := readManifest(fakeHost{files: map[string]string{"p": text}}, "p"); err == nil {
			t.Error("read " + text)
		}
	}
	const head = `{"lockfileVersion":3,"packages":`
	for _, text := range []string{`[]`, `{"lockfileVersion":3}`, `{"lockfileVersion":3,"dependencies":{}}`,
		head + `{"elsewhere":{}}}`, head + `{"node_modules/../x":{}}}`, head + `{"node_modules/x":1}}`,
		head + `{"node_modules/x":{"Resolved":"y"}}}`} {
		if err := checkLock(fakeHost{files: map[string]string{"l": text}}, "l", nil, nil); err == nil {
			t.Error("accepted " + text)
		}
	}
	if err := checkLock(fakeHost{}, "absent", nil, nil); err == nil {
		t.Error("an absent lockfile passed")
	}
	ok := head + `{"":{},"../a":{},"../a/node_modules/x":{"version":"1.0.0","resolved":"https://registry.npmjs.org/x/-/x-1.0.0.tgz","integrity":"sha512-AA=="},` +
		`"node_modules/a":{"resolved":"../a","link":true}}}`
	if err := checkLock(fakeHost{files: map[string]string{"l": ok}}, "l", map[string]string{"a": "../a"}, nil); err != nil {
		t.Error(err)
	}
}

// A source that names its own source map can have the runtime credit lines of
// code that never ran.  The compiler writes the map, and nothing else may.
func TestOnlyTheCompilerWritesSourceMaps(t *testing.T) {
	const unitMap = `,"sourceMap":true`
	with := func(unit, parent string) func(h fakeHost, d []kp.Declared, r map[string]string) {
		return func(h fakeHost, d []kp.Declared, r map[string]string) {
			h.files["tsconfig.unit.json"] = strings.Replace(h.files["tsconfig.unit.json"], unitMap, unit, 1)
			if parent != "" {
				h.files["tsconfig.unit.json"] = strings.Replace(h.files["tsconfig.unit.json"], `{"compilerOptions"`, `{"extends":"./tsconfig.json","compilerOptions"`, 1)
				h.files["tsconfig.json"] = strings.Replace(h.files["tsconfig.json"], `"strict":true`, `"strict":true`+parent, 1)
			}
		}
	}
	for name, plant := range map[string]func(h fakeHost, d []kp.Declared, r map[string]string){
		"no source map":               with("", ""),
		"source map off":              with(`,"sourceMap":false`, ""),
		"a map that is not a boolean": with(`,"sourceMap":"true"`, ""),
		"the child turning a map off": with(`,"sourceMap":false`, unitMap),
		"the parent's map being off":  with("", `,"sourceMap":false`),
		"a map comment in a source": func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			h.files["src/lz77.ts"] += "//# sourceMappingURL=data:application/json;base64,e30=\n"
		},
		"a map name in a source string": func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			h.files["src/lz77.ts"] += "const s = \"sourceMappingURL\";\n"
		},
		"a source URL in a source": func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			h.files["src/lz77.ts"] += "//# sourceURL=x.ts\n"
		},
		"a map comment in a test": func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			h.files["tests/lz77.test.ts"] += "//@ sourceMappingURL=x.map\n"
		},
	} {
		if err := expand(plant); err == nil {
			t.Error("expanded with " + name)
		}
	}
	for name, plant := range map[string]func(h fakeHost, d []kp.Declared, r map[string]string){
		"the parent's map":           with("", unitMap),
		"the child turning a map on": with(unitMap, `,"sourceMap":false`),
	} {
		if err := expand(plant); err != nil {
			t.Error(name, err)
		}
	}
	for file, text := range map[string]string{
		"src/lz77.ts":        "//# sourceMappingURL=data:application/json;base64,e30=\n",
		"tests/lz77.test.ts": "// sourceURL\n",
	} {
		h := newHost()
		h.files[file] += text
		refused(t, judge(t, h, tapOf(good()), goodRecords, nil), "source-map-comment")
	}
}

// Every specifier in a source is a file of src/, a builtin by its node: name,
// or a declared dependency, however it is written.
func TestSourceImportsOnlyWhatIsDeclared(t *testing.T) {
	for name, text := range map[string]string{
		"an inline module":          "await import(\"data:text/javascript,1\");\n",
		"an inline require":         "require('data:text/javascript,1');\n",
		"a subpath import":          "await import(\"#inner\");\n",
		"an absolute path":          "await import(\"/tmp/impl.js\");\n",
		"an undeclared package":     "await import(\"left-pad\");\n",
		"an undeclared import":      "import x from \"left-pad\";\n",
		"an undeclared require":     "const x = require(/* a */ \"left-pad\");\n",
		"an unprefixed builtin":     "import fs from \"fs\";\n",
		"a way up in a package":     "import x from \"typescript/../../lib/impl.js\";\n",
		"the module builtin":        "import m from \"node:module\";\n",
		"a made require":            "const r = createRequire(here);\n",
		"a builtin without imports": "process.getBuiltinModule(\"node:fs\");\n",
		"a path reference":          "/// <reference path=\"./index.ts\" />\n",
	} {
		h := newHost()
		h.files["src/lz77.ts"] += text
		if v := judge(t, h, tapOf(good()), goodRecords, nil); v.Passed {
			t.Error("passed with " + name)
		}
	}
	h := newHost()
	h.files["src/lz77.ts"] += "import a from \"typescript\";\nimport b from \"typescript/lib/x.js\";\nimport c from \"node:path\";\n" +
		"await import(\"typescript\");\nimport d from \"@coding-adventures/lz77\";\nimport e from \".\";\n"
	if v := judge(t, h, tapOf(good()), goodRecords, nil); !v.Passed {
		t.Error(v.Failures)
	}
}

// The address in the lockfile is the one the registry has for that name and
// version, not some other package's.
func TestLockedAddressIsTheEntrysOwn(t *testing.T) {
	const head = `{"lockfileVersion":3,"packages":{"node_modules/`
	const integrity = `,"integrity":"sha512-AA=="}}}`
	at := func(key, rest, url string) error {
		return checkLock(fakeHost{files: map[string]string{"l": head + key + `":{` + rest + `"resolved":"https://registry.npmjs.org/` + url + `"` + integrity}}, "l", nil, nil)
	}
	for name, c := range map[string][3]string{
		"another package":  {"left", `"version":"1.0.0",`, "right/-/right-1.0.0.tgz"},
		"another version":  {"left", `"version":"1.0.0",`, "left/-/left-2.0.0.tgz"},
		"no version":       {"left", ``, "left/-/left-1.0.0.tgz"},
		"an alias":         {"left", `"name":"right","version":"1.0.0",`, "right/-/right-1.0.0.tgz"},
		"the wrong scope":  {"@a/x", `"version":"1.0.0",`, "@b/x/-/x-1.0.0.tgz"},
		"an unscoped twin": {"@a/x", `"version":"1.0.0",`, "x/-/x-1.0.0.tgz"},
		"a query":          {"left", `"version":"1.0.0",`, "left/-/left-1.0.0.tgz?x=1"},
		"a nested other":   {"a/node_modules/left", `"version":"1.0.0",`, "a/-/a-1.0.0.tgz"},
	} {
		if err := at(c[0], c[1], c[2]); err == nil {
			t.Error("accepted " + name)
		}
	}
	for key, url := range map[string]string{
		"left": "left/-/left-1.0.0.tgz", "@a/x": "@a/x/-/x-1.0.0.tgz", "a/node_modules/@s/y": "@s/y/-/y-1.0.0.tgz",
	} {
		if err := at(key, `"version":"1.0.0",`, url); err != nil {
			t.Error(err)
		}
	}
}

// Every tool in the run has to see the same lines in the same file.  The
// compiler reads UTF-16, and ends a line at U+2028, U+2029 and a lone carriage
// return; the coverage reader and these checks do neither.
func TestSourceTextIsOneThingToEveryTool(t *testing.T) {
	wide := "\xff\xfe" + strings.Join(strings.Split("// @ts-nocheck\n", ""), "\x00") + "\x00"
	bad := map[string]string{
		"a line separator":      "// \u2028\n",
		"a paragraph separator": "// \u2029\n",
		"a lone return":         "// a\rb\n",
		"a return at the end":   "// a\r",
		"a byte-order mark":     "\ufeff",
		"UTF-16":                wide,
		"invalid UTF-8":         "// \xc0\n",
		"a NUL":                 "// \x00\n",
	}
	files := []string{"src/lz77.ts", "tests/lz77.test.ts", "tsconfig.json", "tsconfig.unit.json"}
	for name, text := range bad {
		for _, file := range files {
			// Ahead of the file, where a byte-order mark would be.
			plant := func(h fakeHost) { h.files[file] = text + h.files[file] }
			err := expand(func(h fakeHost, _ []kp.Declared, _ map[string]string) { plant(h) })
			if err == nil || !strings.Contains(err.Error(), "source-text-encoding") {
				t.Errorf("%s in %s: planned: %v", name, file, err)
			}
			h := newHost()
			plant(h)
			v := judge(t, h, tapOf(good()), goodRecords, nil)
			found := false
			for _, f := range v.Failures {
				found = found || f.Code == "source-text-encoding"
			}
			if !found {
				t.Errorf("%s in %s: judged: %v", name, file, v.Failures)
			}
		}
	}
	// Windows line ends are one line end to everything.
	err := expand(func(h fakeHost, _ []kp.Declared, _ map[string]string) {
		for _, file := range files {
			h.files[file] = strings.ReplaceAll(h.files[file], "\n", "\r\n") + "\r\n"
		}
	})
	if err != nil {
		t.Error(err)
	}
}

// The package imports itself by its exact name and nothing under it, so no
// "exports" or "imports" map is needed, and none is taken.
func TestTheManifestCannotWidenImports(t *testing.T) {
	passes := func(manifest, line string) bool {
		h := newHost()
		if manifest != "" {
			h.files["package.json"] = manifest
		}
		h.files["src/lz77.ts"] += line
		return judge(t, h, tapOf(good()), goodRecords, nil).Passed
	}
	const self = "@coding-adventures/lz77"
	with := func(more string) string { return `{"name":"` + self + `",` + more + `}` }
	if !passes("", "import a from \""+self+"\";\n") {
		t.Error("the package's own name was refused")
	}
	for name, c := range map[string][2]string{
		"a path under itself":    {"", "import a from \"" + self + "/hidden\";\n"},
		"itself as a dependency": {with(`"dependencies":{"` + self + `":"1"}`), "import a from \"" + self + "/hidden\";\n"},
		"exports":                {with(`"exports":{".":"./dist/index.js"}`), ""},
		"imports":                {with(`"imports":{"#x":"./x.js"}`), ""},
		"a data: dependency":     {with(`"dependencies":{"data:text":"1"}`), "import a from \"data:text/javascript,1\";\n"},
		"a # dependency":         {with(`"dependencies":{"#x":"1"}`), "import a from \"#x\";\n"},
		"a path dependency":      {with(`"dependencies":{"":"1","/abs":"1"}`), "import a from \"/abs\";\n"},
		"a builtin's name":       {with(`"dependencies":{"module":"1"}`), "import a from \"module\";\n"},
		"an unusable name":       {with(`"dependencies":{"UPPER case":"1"}`), "import a from \"UPPER case\";\n"},
	} {
		if passes(c[0], c[1]) {
			t.Error("passed with " + name)
		}
	}
	for _, key := range []string{`"exports":"./x.js"`, `"imports":{}`, `"Exports":{}`} {
		err := expand(func(h fakeHost, _ []kp.Declared, _ map[string]string) {
			h.files["package.json"] = strings.Replace(h.files["package.json"], `"devDependencies"`, key+`,"devDependencies"`, 1)
		})
		if err == nil {
			t.Error("expanded with " + key)
		}
	}
}

// A name's letters may be written as escapes, which a search for the name does
// not see.
func TestEscapedNamesAreRefused(t *testing.T) {
	for name, line := range map[string]string{
		"a made require":  "const r = create\\u0052equire(here);\n",
		"the long escape": "const r = create\\u{52}equire(here);\n",
		"a require":       "r\\u0065quire(\"left-pad\");\n",
		"a builtin":       "process.getBuiltin\\u{0004D}odule(\"node:fs\");\n",
	} {
		h := newHost()
		h.files["src/lz77.ts"] += line
		if judge(t, h, tapOf(good()), goodRecords, nil).Passed {
			t.Error("passed with " + name)
		}
	}
	h := newHost()
	h.files["src/lz77.ts"] += "const s = \"\\u00e9\\u{1F600}\\u002e\";\n"
	if v := judge(t, h, tapOf(good()), goodRecords, nil); !v.Passed {
		t.Error(v.Failures)
	}
}

// A function on one line that nothing calls costs no line and adds no branch,
// so every function must also have been called.
func TestEveryFunctionIsCalled(t *testing.T) {
	// One source's record with the function lines the runner writes.
	with := func(functions string) string {
		return "TN:\nSF:src/lz77.ts\n" + functions + "BRF:32\nBRH:32\nLH:314\nLF:314\nend_of_record\n"
	}
	const called = "FN:1,compress\nFN:9,neverRan\nFNDA:3,compress\nFNDA:1,neverRan\nFNF:2\nFNH:2\n"
	if v := judge(t, newHost(), tapOf(good()), with(called), nil); !v.Passed {
		t.Fatal(v.Failures)
	}
	uncalled := strings.Replace(strings.Replace(called, "FNDA:1,", "FNDA:0,", 1), "FNH:2", "FNH:1", 1)
	v := judge(t, newHost(), tapOf(good()), with(uncalled), nil)
	refused(t, v, "function-coverage")
	if !strings.Contains(v.Failures[0].Detail, "src/lz77.ts: never called: neverRan") {
		t.Error(v.Failures)
	}
	// The barrel is measured by nothing else, but what it reports counts.
	barrelRecord := strings.Replace(with(uncalled), "src/lz77.ts", "src/index.ts", 1)
	refused(t, judge(t, newHost(), tapOf(good()), with(called)+strings.TrimPrefix(barrelRecord, "TN:\n"), nil), "function-coverage")

	for name, functions := range map[string]string{
		"no function counts":          "",
		"no found count":              "FNH:0\n",
		"no hit count":                "FNF:0\n",
		"two found counts":            "FNF:0\nFNF:0\nFNH:0\n",
		"a count that is no number":   "FNF:x\nFNH:0\n",
		"more hit than found":         "FNF:0\nFNH:1\n",
		"an uncalled one counted hit": strings.Replace(called, "FNDA:1,", "FNDA:0,", 1),
		"a function with no count":    strings.Replace(called, "FNDA:1,neverRan\n", "", 1),
		"a count with no function":    strings.Replace(called, "FN:9,neverRan\n", "", 1),
		"counts for other names":      strings.Replace(called, "FNDA:1,neverRan", "FNDA:1,other", 1),
		"a name with no line":         strings.Replace(called, "FN:9,", "FN:", 1),
		"a count that is not one":     strings.Replace(called, "FNDA:1,", "FNDA:-1,", 1),
		"fewer than found":            strings.Replace(called, "FNF:2\nFNH:2", "FNF:3\nFNH:2", 1),
		"a line of no known kind":     called + "rest of a name\n",
	} {
		if v := judge(t, newHost(), tapOf(good()), with(functions), nil); v.Passed {
			t.Error("passed with " + name)
		}
	}
}
