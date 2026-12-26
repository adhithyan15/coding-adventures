package pilotgate

import (
	"strings"
	"testing"
)

// CWE-427 (uncontrolled search path element): a second spelling of the test
// library, which a case-insensitive file system stages over base's.
func TestCWE427_AnotherSpellingOfAJudgePathIsRefused(t *testing.T) {
	for _, name := range []string{
		"code/packages/typescript/Test-Bootstrap/src/index.ts",
		"code/packages/TypeScript/test-bootstrap/src/index.ts",
		"code/packages/typescript/te\u017ft-bootstrap/src/index.ts",
		"code/packages/typescript/test-bootstrap./src/index.ts",
		"code/packages/typescript/test-bootstrap /src/index.ts",
		"code/packages/typescript/TEST-B~1/src/index.ts",
		"code/packages/typescript/Test-Bootstrap",
		"code/packages/typescript/test-bootstrap",
		"code/packages/typescript/TSConfig.base.json",
	} {
		head := repository(t)
		head[name] = ""
		refused(t, validate(t, head, repository(t), name), "judge-path-alias", name)
	}
	prefixes := JudgeSources(input(nil, nil).Packs)
	if got := judgeAliases([]string{"code/packages/typescript/test-bootstrap/src/x.ts", "code/packages/typescript/lz77/a",
		"code/packages/typescript/test-bootstrap-cli/a", "code/packages/typescript/t", "a~b"}, prefixes); len(got) != 0 {
		t.Fatal(got)
	}
}

// CWE-22 (path traversal): a declaration that stages a head directory beside
// the package.
func TestCWE22_ADeclaredInputOutsideTheJudgeIsRefused(t *testing.T) {
	for _, rel := range []string{"../evil/data.txt", "../Test-Bootstrap/data.txt"} {
		head := repository(t)
		head["code/packages/typescript/evil/data.txt"] = "x"
		head["code/packages/typescript/Test-Bootstrap/data.txt"] = "x"
		redeclare(t, head, "unit", func(value map[string]any) {
			value["inputs"] = append(value["inputs"].([]any), rel)
		})
		refused(t, validate(t, head, repository(t)), "input-outside-judge", rel)
	}
}

// CWE-427: the test library taken from somewhere else than the judge's copy.
func TestCWE427_ToolingFromElsewhereIsRefused(t *testing.T) {
	const manifest = lz77 + "/package.json"
	const spec = `"@coding-adventures/test-bootstrap": "file:../test-bootstrap"`
	for _, c := range []struct{ new, code string }{
		// Another directory, with the judge's kept under a second name so that
		// its actions still plan.
		{`"@coding-adventures/test-bootstrap": "file:../evil", "x": "file:../test-bootstrap"`, "dependency-outside-judge"},
		{`"@coding-adventures/test-bootstrap": "9.9.9", "x": "file:../test-bootstrap"`, "dependency-replaced"},
		// An alias is not a version: the pack refuses the manifest itself
		// (CWE-494), before there is anything to compare with base.
		{`"@coding-adventures/test-bootstrap": "npm:evil@1", "x": "file:../test-bootstrap"`, "marker-stale"},
	} {
		head := repository(t)
		head.edit(t, manifest, spec, c.new)
		v := validate(t, head, repository(t), manifest)
		// The pack may refuse the changed manifest first; either way the
		// change does not pass.
		if len(v.Failures) == 0 {
			t.Fatal(c.new + " passed")
		}
		var direct Validation
		got, err := inspect(input(nil, nil).Packs, repository(t), "typescript/lz77")
		if err != nil {
			t.Fatal(err)
		}
		toolingRules(&direct, "typescript/lz77", input(head, repository(t)), head, got)
		if !strings.Contains(codes(direct.Failures), c.code) {
			t.Error(c.new, direct.Failures)
		}
	}
}

func TestToolingRulesFailClosed(t *testing.T) {
	const manifest = lz77 + "/package.json"
	got, err := inspect(input(nil, nil).Packs, repository(t), "typescript/lz77")
	if err != nil {
		t.Fatal(err)
	}
	check := func(head, base tree, want string) {
		t.Helper()
		var v Validation
		toolingRules(&v, "typescript/lz77", input(head, base), head, got)
		if codes(v.Failures) != want {
			t.Errorf("wanted %q, got %v", want, v.Failures)
		}
	}
	check(repository(t), repository(t), "")
	broken := repository(t)
	broken[manifest] = "not json"
	check(broken, repository(t), "marker-stale")
	check(repository(t), broken, "marker-stale")
	// A package that base does not have at all has nothing to keep to.
	check(repository(t), tree{}, "")
}
