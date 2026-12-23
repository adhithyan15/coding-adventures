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
	const full = "LF:1\nLH:1\nBRF:1\nBRH:1"
	for name, method := range map[string]string{
		"a whole record":   "x\nend_of_record\n" + rec("src/lz77.ts", 1, 1, 1, 1),
		"a new file":       "x\nSF:src/lz77.ts",
		"counts":           "x\n" + full,
		"an early close":   "x\nend_of_record",
		"another file":     "x\n" + full + "\nend_of_record\nSF:src/other.ts",
		"into the barrel":  "x\n" + full + "\nend_of_record\nSF:src/index.ts",
		"a type-only file": "x\n" + full + "\nend_of_record\nSF:src/types.ts",
	} {
		records := "SF:src/lz77.ts\nFN:1," + method + "\nFNDA:1," + method + "\nBRF:32\nBRH:0\nLH:0\nLF:314\nend_of_record\n"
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
		if err := checkLock(fakeHost{files: map[string]string{"l": text}}, "l", nil); err == nil {
			t.Error("accepted " + text)
		}
	}
	if err := checkLock(fakeHost{}, "absent", nil); err == nil {
		t.Error("an absent lockfile passed")
	}
	ok := head + `{"":{},"../a":{},"../a/node_modules/x":{"resolved":"https://registry.npmjs.org/x","integrity":"sha512-AA=="},` +
		`"node_modules/a":{"resolved":"../a","link":true}}}`
	if err := checkLock(fakeHost{files: map[string]string{"l": ok}}, "l", map[string]string{"a": "../a"}); err != nil {
		t.Error(err)
	}
}
