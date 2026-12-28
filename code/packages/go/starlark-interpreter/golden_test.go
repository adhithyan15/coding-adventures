// Golden test: the repository's own rule libraries must keep producing the
// same target dicts.  testdata/rules.golden.json was first recorded with the
// bytecode-VM interpreter this evaluator replaced (issue #24128), so it
// proves the rewrite did not change what the library and program rules say.
//
// Regenerate deliberately with: go test -run Golden -update-golden
package starlarkinterpreter

import (
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"testing"
)

var updateGolden = flag.Bool("update-golden", false, "rewrite testdata/rules.golden.json")

// repoRoot is four directories above code/packages/go/starlark-interpreter.
const repoRoot = "../../../.."

func repoResolver(label string) (string, error) {
	data, err := os.ReadFile(filepath.Join(repoRoot, label))
	return string(data), err
}

// ruleDef finds `def name(params):` for the rules a BUILD file can call.
var ruleDef = regexp.MustCompile(`(?m)^def ([a-z]+_(?:library|binary))\(([^)]*)\):`)

func repoRuleOutputs(t *testing.T) []byte {
	t.Helper()
	files, err := filepath.Glob(filepath.Join(repoRoot, "code/packages/starlark/*-rules/*.star"))
	if err != nil || len(files) == 0 {
		t.Fatalf("no rule files found: %v", err)
	}
	sort.Strings(files)
	outputs := map[string]interface{}{}
	for _, file := range files {
		source, err := os.ReadFile(file)
		if err != nil {
			t.Fatal(err)
		}
		label := strings.TrimPrefix(filepath.ToSlash(file), repoRoot+"/")
		for _, m := range ruleDef.FindAllStringSubmatch(string(source), -1) {
			rule, params := m[1], m[2]
			calls := []string{`name = "n"`, `name = "n", srcs = ["a"], deps = ["go/b", "go/c"]`}
			if strings.Contains(params, "test_runner") {
				for _, r := range []string{"pytest", "unittest", "vitest", "node", "minitest", "rspec"} {
					calls = append(calls, fmt.Sprintf(`name = "n", test_runner = %q`, r))
				}
			}
			if strings.Contains(params, "entry_point") {
				calls = append(calls, `name = "n", entry_point = "x/y"`)
			}
			for _, args := range calls {
				program := fmt.Sprintf("load(%q, %q)\n_targets = [%s(%s)]\n", label, rule, rule, args)
				result, err := NewInterpreter(WithFileResolver(repoResolver)).Interpret(program)
				if err != nil {
					t.Fatalf("%s %s(%s): %v", label, rule, args, err)
				}
				outputs[label+" "+rule+"("+args+")"] = result.Variables["_targets"]
			}
		}
	}
	data, err := json.MarshalIndent(outputs, "", " ")
	if err != nil {
		t.Fatal(err)
	}
	return append(data, '\n')
}

func TestRepositoryRulesGolden(t *testing.T) {
	got := repoRuleOutputs(t)
	const path = "testdata/rules.golden.json"
	if *updateGolden {
		if err := os.WriteFile(path, got, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	want, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if strings.ReplaceAll(string(want), "\r\n", "\n") != string(got) {
		t.Fatalf("rule output changed; first difference near:\n%s", firstDiff(string(want), string(got)))
	}
}

func firstDiff(a, b string) string {
	i := 0
	for i < len(a) && i < len(b) && a[i] == b[i] {
		i++
	}
	lo := max(i-200, 0)
	return fmt.Sprintf("want: %s\ngot:  %s", a[lo:min(i+200, len(a))], b[lo:min(i+200, len(b))])
}
