package starlark

// Tests for the TypeScript rules' generated commands (issue #24135).
//
// The shared fixture says what every build tool must generate. This file holds
// the Go tool and the two rule files to it, then runs the generated test step
// in throwaway directories to show that it fails closed.

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"runtime"
	"strings"
	"testing"

	interpreter "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-interpreter"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cmdrender"
)

const typescriptCommandFixture = "code/specs/fixtures/typescript-rule-commands-v1/commands.json"

type typescriptCommandCase struct {
	Rule       string   `json:"rule"`
	TestRunner string   `json:"test_runner"`
	Commands   []string `json:"commands"`
}

// repositoryRoot is six levels above this package's directory:
// code/programs/go/build-tool/internal/starlark.
func repositoryRoot(t *testing.T) string {
	t.Helper()
	root, err := filepath.Abs("../../../../../..")
	if err != nil {
		t.Fatal(err)
	}
	return root
}

func typescriptCommandCases(t *testing.T) []typescriptCommandCase {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join(repositoryRoot(t), filepath.FromSlash(typescriptCommandFixture)))
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		Cases []typescriptCommandCase `json:"cases"`
	}
	if err := json.Unmarshal(raw, &fixture); err != nil {
		t.Fatal(err)
	}
	if len(fixture.Cases) == 0 {
		t.Fatal("fixture has no cases")
	}
	return fixture.Cases
}

// interpretInRepository runs source with load() resolved against root, and
// returns the program's variables.
func interpretInRepository(t *testing.T, root, source string) map[string]interface{} {
	t.Helper()
	resolve := func(label string) (string, error) {
		data, err := os.ReadFile(filepath.Join(root, filepath.FromSlash(label)))
		return string(data), err
	}
	result, err := interpreter.NewInterpreter(
		interpreter.WithFileResolver(resolve),
		interpreter.WithGlobals(map[string]interface{}{"_ctx": BuildContext("linux", "amd64", 1, true, root)}),
	).Interpret(source)
	if err != nil {
		t.Fatal(err)
	}
	return result.Variables
}

func TestTypeScriptCommandsMatchSharedFixture(t *testing.T) {
	for _, c := range typescriptCommandCases(t) {
		got := GenerateCommands(Target{Rule: c.Rule, TestRunner: c.TestRunner})
		if !reflect.DeepEqual(got, c.Commands) {
			t.Errorf("%s test_runner=%q: got %q, want %q", c.Rule, c.TestRunner, got, c.Commands)
		}
	}
}

// The rule files carry their own "commands" list, which the Ruby build tool
// renders. Evaluate the real files so they cannot drift from the fixture.
func TestTypeScriptRuleFilesMatchSharedFixture(t *testing.T) {
	root := repositoryRoot(t)
	ruleFiles := map[string]string{
		"ts_library": "code/packages/starlark/library-rules/typescript_library.star",
		"ts_binary":  "code/packages/starlark/program-rules/typescript_binary.star",
	}
	for _, c := range typescriptCommandCases(t) {
		call := c.Rule + `(name = "example"`
		// ts_binary takes no test_runner.
		if c.Rule == "ts_library" {
			call += `, test_runner = "` + c.TestRunner + `"`
		}
		source := `load("` + ruleFiles[c.Rule] + `", "` + c.Rule + `")` + "\n" +
			"target = " + call + ")\n" +
			"commands = target[\"commands\"]\n"
		variables := interpretInRepository(t, root, source)
		commands, ok := variables["commands"].([]interface{})
		if !ok {
			t.Fatalf("%s: commands is %T", c.Rule, variables["commands"])
		}
		got, err := cmdrender.RenderCommands(commands)
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, c.Commands) {
			t.Errorf("%s test_runner=%q: rule file renders %q, want %q", c.Rule, c.TestRunner, got, c.Commands)
		}
	}
}

// The generated test step runs the package's own Vitest or nothing. Each
// directory below is a package; a decoy `vitest` sits on PATH and in the
// parent directory's node_modules, where `npm exec` or module resolution
// could find one.
func TestGeneratedVitestStepFailsClosed(t *testing.T) {
	node, err := exec.LookPath("node")
	if err != nil {
		t.Skip("node is not installed")
	}
	commands := GenerateCommands(Target{Rule: "ts_library"})
	// The step has no quoting or shell syntax, so its fields are its argv.
	argv := strings.Fields(commands[len(commands)-1])
	if argv[0] != "node" {
		t.Fatalf("test step is not a node invocation: %q", commands)
	}

	parent := t.TempDir()
	write := func(path, content string) {
		t.Helper()
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	decoy := filepath.Join(parent, "bin")
	if runtime.GOOS == "windows" {
		write(filepath.Join(decoy, "vitest.cmd"), "@echo DECOY\r\n")
	} else {
		write(filepath.Join(decoy, "vitest"), "#!/bin/sh\necho DECOY\n")
	}
	write(filepath.Join(parent, "node_modules", "vitest", "vitest.mjs"), "console.log('DECOY')\n")

	run := func(pkg string) (string, error) {
		cmd := exec.Command(node, argv[1:]...)
		cmd.Dir = pkg
		// Set for this child only; the test process keeps its environment.
		cmd.Env = append(os.Environ(), "PATH="+decoy+string(os.PathListSeparator)+filepath.Dir(node), "NODE_PATH=")
		out, err := cmd.CombinedOutput()
		return string(out), err
	}

	without := filepath.Join(parent, "without")
	write(filepath.Join(without, "package.json"), "{}\n")
	out, err := run(without)
	if err == nil || strings.Contains(out, "DECOY") || !strings.Contains(out, "Cannot find module") {
		t.Fatalf("a package without vitest must fail to find it; err=%v output:\n%s", err, out)
	}

	// Positive control: the same step runs the package-local file.
	with := filepath.Join(parent, "with")
	write(filepath.Join(with, "node_modules", "vitest", "vitest.mjs"),
		"console.log('LOCAL ' + process.argv.slice(2).join(' '))\n")
	out, err = run(with)
	if err != nil || strings.TrimSpace(out) != "LOCAL run --coverage" {
		t.Fatalf("the installed vitest must run with the same arguments; err=%v output:\n%s", err, out)
	}
}
