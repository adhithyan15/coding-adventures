package npm

import (
	"reflect"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

func TestDescribeAndClaim(t *testing.T) {
	p := New()
	if d := p.Describe(); d.Name != "npm" || len(d.Rules) != 3 {
		t.Fatal(d)
	}
	h := newHost()
	if c, ok := p.Claim(kp.FileList{"package.json"}, h); !ok || c.Package != "@coding-adventures/lz77" {
		t.Fatal(c, ok)
	}
	if _, ok := p.Claim(kp.FileList{"go.mod"}, h); ok {
		t.Fatal("claimed without a manifest")
	}
	h.files["package.json"] = "{"
	if _, ok := p.Claim(kp.FileList{"package.json"}, h); ok {
		t.Fatal("claimed a broken manifest")
	}
}

func TestExpand(t *testing.T) {
	frag, err := New().Expand(kp.Declaration{Actions: declared(), Files: roles()}, newHost())
	if err != nil {
		t.Fatal(err)
	}
	install, build, test := frag.Actions[1], frag.Actions[0], frag.Actions[2]
	if install.Kind != kp.Fetch || !install.Network || !contains(install.Argv[0], "--ignore-scripts") {
		t.Fatalf("%+v", install)
	}
	for _, a := range []kp.Action{build, test} {
		if a.Kind != kp.Exec || a.Network || !reflect.DeepEqual(a.Env, []kp.Env{{Name: "UV_USE_IO_URING", Value: "0"}}) {
			t.Fatalf("%+v", a)
		}
	}
	run := strings.Join(test.Argv[1], " ")
	for _, want := range []string{"--test-coverage-lines=95", "--test-coverage-branches=95",
		"--test-coverage-include=dist-unit/src/**", "--test-coverage-include=src/**/*.ts",
		"--test-reporter-destination={tmp}/lcov.info"} {
		if !strings.Contains(run, want) {
			t.Error(want)
		}
	}
	if test.CoverageFile != "lcov.info" || len(test.TestFiles) != 2 {
		t.Fatalf("%+v", test)
	}
}

func roles() map[string]string {
	return map[string]string{"src/index.ts": "source", "src/lz77.ts": "source", "tsconfig.json": "config",
		"tests/lz77.test.ts": "test", "tests/hostile_headers.test.ts": "test"}
}

// sibling is a world with a "dep:" action for a neighbouring package.
func sibling() (fakeHost, []kp.Declared) {
	h := newHost()
	h.files["package.json"] = `{"dependencies":{"x":"^1"},"devDependencies":{"@c/pbt":"file:../pbt"}}`
	h.files["package-lock.json"] = strings.Replace(goodLock, `"node_modules/typescript"`,
		`"node_modules/@c/pbt":{"resolved":"../pbt","link":true},"node_modules/typescript"`, 1)
	h.files["../pbt/tsconfig.json"] = `{"extends":"../tsconfig.base.json","files":["src/i.ts"]}`
	h.files["../tsconfig.base.json"] = `{"compilerOptions":{"strict":true}}`
	h.files["../pbt/package.json"] = `{"name":"pbt"}`
	h.files["../pbt/package-lock.json"] = goodLock
	d := declared()
	d[1].Inputs = append(d[1].Inputs, "../pbt/package.json")
	d = append(d, kp.Declared{Name: "install:pbt", Rule: ruleInstall, Outputs: []string{"../pbt/node_modules/**"},
		Inputs: []string{"../pbt/package.json", "../pbt/package-lock.json"}},
		kp.Declared{Name: "dep:pbt", Rule: ruleBuild, Uses: []string{"install:pbt"},
			Inputs: []string{"../pbt/package.json", "../pbt/package-lock.json", "../pbt/tsconfig.json", "../tsconfig.base.json"}})
	return h, d
}

// A dependency's file list is its configuration's "files", and only that.
func TestExpandSibling(t *testing.T) {
	h, d := sibling()
	frag, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, h)
	if err != nil {
		t.Fatal(err)
	}
	dep := frag.Actions[4]
	if dep.Dir != "../pbt" || len(dep.Inputs) != 5 || dep.Inputs[4] != "../pbt/src/i.ts" {
		t.Fatal(dep)
	}
	for name, c := range map[string]struct {
		config string
		change func([]kp.Declared)
	}{
		"copies the list": {change: func(d []kp.Declared) { d[4].Inputs = append(d[4].Inputs, "../pbt/src/i.ts") }},
		"no list":         {config: `{}`},
		"a pattern":       {config: `{"files":["src/*.ts"]}`},
		"leaves":          {config: `{"files":["../other/i.ts"]}`},
		"not a source":    {config: `{"files":["secrets.json"]}`},
		"include":         {config: `{"files":["src/i.ts"],"include":["src"]}`},
		"not a dep name":  {change: func(d []kp.Declared) { d[3].Name, d[4].Name = "install:pbt", "also:pbt" }},
	} {
		t.Run(name, func(t *testing.T) {
			h, d := sibling()
			if c.config != "" {
				h.files["../pbt/tsconfig.json"] = c.config
			}
			if c.change != nil {
				c.change(d)
			}
			if _, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, h); err == nil {
				t.Fatal("expanded")
			}
		})
	}
}

// The "files" of a configuration are the declared sources, one for one, and
// every file record is compiled by the action its role asks for.
func TestCompileListMismatch(t *testing.T) {
	built := `"files":["src/index.ts","src/lz77.ts"]`
	for name, c := range map[string]struct {
		build string
		base  string
		roles func(map[string]string)
	}{
		"one path more":         {build: `{"files":["src/index.ts","src/lz77.ts","src/extra.ts"]}`},
		"one path less":         {build: `{"files":["src/index.ts"]}`},
		"no list":               {build: `{}`},
		"include":               {build: `{` + built + `,"include":["src"]}`},
		"exclude":               {build: `{` + built + `,"exclude":["x"]}`},
		"references":            {build: `{` + built + `,"references":[{"path":"x"}]}`},
		"include in the base":   {build: `{` + built + `,"extends":"./tsconfig.base.json"}`, base: `{"include":["src"]}`},
		"base not an input":     {build: `{` + built + `,"extends":"./other.json"}`},
		"base from a package":   {build: `{` + built + `,"extends":"@x/base"}`},
		"extends itself":        {build: `{` + built + `,"extends":"./tsconfig.json"}`},
		"src with another role": {roles: func(r map[string]string) { r["src/lz77.ts"] = "doc" }},
		"a source not built":    {roles: func(r map[string]string) { r["lib/x.ts"] = "source" }},
		"a test not run":        {roles: func(r map[string]string) { r["tests/other.test.ts"] = "test" }},
	} {
		t.Run(name, func(t *testing.T) {
			h, d, r := newHost(), declared(), roles()
			if c.build != "" {
				h.files["tsconfig.json"] = c.build
			}
			if c.base != "" {
				h.files["tsconfig.base.json"] = c.base
				d[0].Inputs = append(d[0].Inputs, "tsconfig.base.json")
			}
			if c.roles != nil {
				c.roles(r)
			}
			_, err := New().Expand(kp.Declaration{Actions: d, Files: r}, h)
			if err == nil || !(strings.Contains(err.Error(), "compile-list-mismatch") || strings.Contains(err.Error(), "must be a declared input")) {
				t.Fatal(err)
			}
		})
	}
}

// A configuration no action compiles with is checked too.
func TestEveryReferencedConfigurationIsChecked(t *testing.T) {
	for name, c := range map[string]struct {
		config string
		input  bool // named as an input of the build, not only as a file
		ok     bool
	}{
		"lists its sources and tests": {config: `{"extends":"./tsconfig.json","files":["src/lz77.ts","tests/lz77.test.ts"]}`, ok: true},
		"a pattern":                   {config: `{"files":["src/lz77.ts"],"include":["tests/**/*.ts"]}`},
		"a pattern and no list":       {config: `{"include":["src"]}`},
		"no list":                     {config: `{"extends":"./tsconfig.json"}`},
		"exclude":                     {config: `{"files":["src/lz77.ts"],"exclude":["x"]}`},
		"an undeclared file":          {config: `{"files":["src/extra.ts"]}`},
		"a file that is not code":     {config: `{"files":["tsconfig.json"]}`},
		"an input with a pattern":     {config: `{"files":["src/lz77.ts"],"include":["src"]}`, input: true},
		"not JSON":                    {config: `//`},
	} {
		t.Run(name, func(t *testing.T) {
			h, d, r := newHost(), declared(), roles()
			h.files["tsconfig.test.json"] = c.config
			if c.input {
				d[0].Inputs = append(d[0].Inputs, "tsconfig.test.json")
			} else {
				r["tsconfig.test.json"] = "config"
			}
			if _, err := New().Expand(kp.Declaration{Actions: d, Files: r}, h); (err == nil) != c.ok {
				t.Fatal(err)
			}
		})
	}
}

func TestExpandRefusals(t *testing.T) {
	type change struct {
		host func(fakeHost)
		decl func([]kp.Declared)
	}
	set := func(file, text string) func(fakeHost) { return func(h fakeHost) { h.files[file] = text } }
	config := func(body string) func(fakeHost) { return set("tsconfig.unit.json", body) }
	all := `"files":["src/index.ts","src/lz77.ts","tests/lz77.test.ts","tests/hostile_headers.test.ts"]`
	out := `"compilerOptions":{"outDir":"dist-unit","rootDir":"."}`
	for name, c := range map[string]change{
		"no manifest":           {host: func(h fakeHost) { delete(h.files, "package.json") }},
		"a far dependency":      {host: set("package.json", `{"dependencies":{"a":"file:../../a"}}`)},
		"a parent dependency":   {host: set("package.json", `{"dependencies":{"a":"file:.."}}`)},
		"unknown sibling":       {decl: func(d []kp.Declared) { d[1].Name = "install:nope" }},
		"unknown sibling build": {decl: func(d []kp.Declared) { d[0].Name = "dep:nope" }},
		"unknown rule":          {decl: func(d []kp.Declared) { d[0].Rule = "make" }},
		"build without install": {decl: func(d []kp.Declared) { d[0].Uses = nil }},
		"install writes more":   {decl: func(d []kp.Declared) { d[1].Outputs = []string{"**"} }},
		"install without lock":  {decl: func(d []kp.Declared) { d[1].Inputs = []string{"package.json"} }},
		"build without config":  {decl: func(d []kp.Declared) { d[0].Inputs = []string{"package.json"} }},
		"build config missing":  {host: func(h fakeHost) { delete(h.files, "tsconfig.json") }},
		"no test names":         {decl: func(d []kp.Declared) { d[2].Tests = nil }},
		"config not an input":   {decl: func(d []kp.Declared) { d[2].Inputs = []string{"package.json"} }},
		"output outside":        {decl: func(d []kp.Declared) { d[2].Outputs = []string{"dist/x.js"} }},
		"a test elsewhere":      {decl: func(d []kp.Declared) { d[2].Inputs = append(d[2].Inputs, "src/a.test.ts") }},
		"no test files": {decl: func(d []kp.Declared) {
			d[2].Inputs = []string{"package.json", "package-lock.json", "tsconfig.json", "tsconfig.unit.json"}
		}},
		"config missing":      {host: func(h fakeHost) { delete(h.files, "tsconfig.unit.json") }},
		"config not JSON":     {host: config("//")},
		"config lists fewer":  {host: config(`{"files":["tests/lz77.test.ts"],"include":[],` + out + `}`)},
		"config lists more":   {host: config(`{` + strings.Replace(all, "]", `,"src/extra.ts"]`, 1) + `,"include":[],` + out + `}`)},
		"config adds tests":   {host: config(`{` + all + `,"include":["tests/**"],` + out + `}`)},
		"config writes there": {host: config(`{` + all + `,"include":[],"compilerOptions":{"outDir":"../x","rootDir":"."}}`)},
	} {
		t.Run(name, func(t *testing.T) {
			h, d := newHost(), declared()
			if c.host != nil {
				c.host(h)
			}
			if c.decl != nil {
				c.decl(d)
			}
			if _, err := New().Expand(kp.Declaration{Actions: d, Files: roles()}, h); err == nil {
				t.Fatal("expanded")
			}
		})
	}
	d := declared()
	d[2].Name = "unit:x"
	h := newHost()
	h.files["package.json"] = `{"dependencies":{"x":"file:../x"}}`
	if _, err := New().Expand(kp.Declaration{Actions: d[2:], Files: roles()}, h); err == nil {
		t.Fatal("tests ran in a sibling")
	}
}
