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
	frag, err := New().Expand(kp.Declaration{Actions: declared()}, newHost())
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

func TestExpandSibling(t *testing.T) {
	h := newHost()
	h.files["package.json"] = `{"dependencies":{"x":"^1"},"devDependencies":{"@c/pbt":"file:../pbt"}}`
	d := declared()
	d[1].Inputs = append(d[1].Inputs, "../pbt/package.json")
	d = append(d, kp.Declared{Name: "install:pbt", Rule: ruleInstall, Outputs: []string{"../pbt/node_modules/**"},
		Inputs: []string{"../pbt/package.json", "../pbt/package-lock.json"}},
		kp.Declared{Name: "dep:pbt", Rule: ruleBuild, Uses: []string{"install:pbt"},
			Inputs: []string{"../pbt/package.json", "../pbt/package-lock.json", "../pbt/tsconfig.json"}})
	frag, err := New().Expand(kp.Declaration{Actions: d}, h)
	if err != nil || frag.Actions[4].Dir != "../pbt" {
		t.Fatal(err)
	}
}

func TestExpandRefusals(t *testing.T) {
	type change struct {
		host func(fakeHost)
		decl func([]kp.Declared)
	}
	set := func(file, text string) func(fakeHost) { return func(h fakeHost) { h.files[file] = text } }
	config := func(body string) func(fakeHost) { return set("tsconfig.unit.json", body) }
	both := `"files":["tests/lz77.test.ts","tests/hostile_headers.test.ts"]`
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
		"no test names":         {decl: func(d []kp.Declared) { d[2].Tests = nil }},
		"config not an input":   {decl: func(d []kp.Declared) { d[2].Inputs = []string{"package.json"} }},
		"two outputs":           {decl: func(d []kp.Declared) { d[2].Outputs = []string{"a/**", "b/**"} }},
		"globbed tests":         {decl: func(d []kp.Declared) { d[2].Inputs = append(d[2].Inputs, "tests/*.test.ts") }},
		"no test files": {decl: func(d []kp.Declared) {
			d[2].Inputs = []string{"package.json", "package-lock.json", "tsconfig.json", "tsconfig.unit.json"}
		}},
		"config missing":      {host: func(h fakeHost) { delete(h.files, "tsconfig.unit.json") }},
		"config not JSON":     {host: config("//")},
		"config lists fewer":  {host: config(`{"files":["tests/lz77.test.ts"]}`)},
		"config adds tests":   {host: config(`{` + both + `,"include":["tests/**"]}`)},
		"config writes there": {host: config(`{` + both + `,"compilerOptions":{"outDir":"dist","rootDir":"."}}`)},
	} {
		t.Run(name, func(t *testing.T) {
			h, d := newHost(), declared()
			if c.host != nil {
				c.host(h)
			}
			if c.decl != nil {
				c.decl(d)
			}
			if _, err := New().Expand(kp.Declaration{Actions: d}, h); err == nil {
				t.Fatal("expanded")
			}
		})
	}
	d := declared()
	d[2].Name = "unit:x"
	h := newHost()
	h.files["package.json"] = `{"dependencies":{"x":"file:../x"}}`
	if _, err := New().Expand(kp.Declaration{Actions: d[2:]}, h); err == nil {
		t.Fatal("tests ran in a sibling")
	}
}
