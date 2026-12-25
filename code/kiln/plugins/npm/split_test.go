package npm

import (
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// A package may split its tests over several actions: each is told every test
// file, and a file that no action runs is still refused.
func TestTestFilesMayBeSplitOverActions(t *testing.T) {
	host := newHost()
	host.files["tsconfig.bounds.json"] = `{"compilerOptions":{"outDir":"dist-bounds","rootDir":".","strict":true,` +
		`"sourceMap":true},"files":["src/index.ts","src/lz77.ts","tests/bounds.test.ts"],"include":[]}`
	host.files["tests/bounds.test.ts"] = "export {};\n"
	decl := append(declared(), kp.Declared{Name: "bounds", Rule: ruleTest, Uses: []string{"install"},
		Outputs: []string{"dist-bounds/src/lz77.js"}, Tests: names,
		Inputs: []string{"package.json", "package-lock.json", "src/index.ts", "src/lz77.ts",
			"tests/bounds.test.ts", "tsconfig.json", "tsconfig.bounds.json"}})
	files := roles()
	files["tests/bounds.test.ts"], files["tsconfig.bounds.json"] = "test", "config"
	frag, err := New().Expand(kp.Declaration{Actions: decl, Files: files}, host)
	if err != nil {
		t.Fatal(err)
	}
	want := "tests/bounds.test.ts tests/hostile_headers.test.ts tests/lz77.test.ts"
	for _, a := range frag.Actions {
		if a.Rule != ruleTest {
			continue
		}
		if got := strings.Join(a.PackageTests, " "); got != want {
			t.Fatal(a.Name, got)
		}
		v := kp.Verdict{Passed: true}
		judgeTestFiles(&v, a, host, host)
		if !v.Passed {
			t.Error(a.Name, v.Failures)
		}
		host.files["tests/nobody.test.ts"] = "export {};\n"
		v = kp.Verdict{Passed: true}
		judgeTestFiles(&v, a, host, host)
		refused(t, v, "test-file-undeclared")
		delete(host.files, "tests/nobody.test.ts")
	}
}
