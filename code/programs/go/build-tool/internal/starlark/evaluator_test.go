package starlark

import (
	"os"
	"path/filepath"
	"testing"
)

// TestIsStarlarkBuild verifies detection of Starlark vs shell BUILD files.
func TestIsStarlarkBuild(t *testing.T) {
	tests := []struct {
		name    string
		content string
		want    bool
	}{
		{
			name:    "load statement",
			content: `load("code/packages/starlark/library-rules/python_library.star", "py_library")`,
			want:    true,
		},
		{
			name: "load with leading comments",
			content: `# This is a comment
# Another comment

load("code/packages/starlark/library-rules/go_library.star", "go_library")`,
			want: true,
		},
		{
			name:    "py_library call",
			content: `py_library(name = "foo", srcs = ["src/**/*.py"])`,
			want:    true,
		},
		{
			name:    "go_library call",
			content: `go_library(name = "bar")`,
			want:    true,
		},
		{
			name:    "def statement",
			content: `def my_rule(name): pass`,
			want:    true,
		},
		{
			name:    "shell command",
			content: `go build ./...`,
			want:    false,
		},
		{
			name: "shell with comments",
			content: `# Build and test
go build ./...
go test ./... -v`,
			want: false,
		},
		{
			name:    "empty file",
			content: "",
			want:    false,
		},
		{
			name:    "only comments",
			content: "# just a comment\n# another",
			want:    false,
		},
		{
			name:    "echo command",
			content: `echo "hello"`,
			want:    false,
		},
		{
			name:    "ts_library call",
			content: `ts_library(name = "foo")`,
			want:    true,
		},
		{
			name:    "rust_binary call",
			content: `rust_binary(name = "foo")`,
			want:    true,
		},
		{name: "byte order mark", content: "\xEF\xBB\xBFload(\"a.star\", \"b\")", want: true},
		{name: "space before the parenthesis", content: `load ("a.star", "b")`, want: true},
		{name: "rule call with a space", content: `go_library (name = "x")`, want: true},
		{name: "docstring then load", content: "\"\"\"Docs.\"\"\"\nload(\"a.star\", \"b\")\n", want: true},
		{name: "assignment then load", content: "X = 1\r\nload(\"a.star\", \"b\")\r\n", want: true},
		{name: "assignment then def", content: "X = 1\ndef\tf():\n    pass\n", want: true},
		{name: "shell line then rule call", content: "echo hi\npy_library(name = \"x\")\n", want: true},
		{name: "indented first line", content: "  load(\"a.star\", \"b\")\n", want: true},
		{name: "indented later line", content: "echo hi \\\n    load(x)\n", want: false},
		{name: "load inside a shell line", content: "echo \"load(x)\"\npython -c 'def f(): pass'\n", want: false},
		{name: "_targets with no load", content: "_targets = [{\"rule\": \"go_library\", \"name\": \"x\"}]\n", want: true},
		{name: "_targets after a shell line", content: "echo hi\n_targets=[]\n", want: true},
		{name: "load after a semicolon", content: "X = 1; load(\"r.star\", \"py_library\")\n", want: true},
		{name: "load (spaced) after a later semicolon", content: "echo hi\nX = 1 ;load (\"r.star\", \"a\")\n", want: true},
		{name: "_targets.append with no load", content: "_targets.append({\"rule\": \"go_library\", \"name\": \"x\"})\n", want: true},
		{name: "_targets . append after a shell line", content: "echo hi\n_targets .append(x)\n", want: true},
		{name: "indented _targets.append after the first line", content: "echo hi \\\n    _targets.append(x)\n", want: false},
		{name: "dotted names that only contain _targets", content: "MY_targets.sh\n_targets_dir.sh\necho _targets.append\n", want: false},
		{name: "indented _targets after the first line", content: "echo hi \\\n    _targets = 1\n", want: false},
		{name: "names that only contain _targets", content: "MY_targets=1 make\n_targets_dir=x make\necho _targets = 1\n", want: false},
		{name: "a command after a semicolon", content: "cd x; loader (y); ./load(z)\n", want: false},
		{name: "longer command names", content: "loader(x)\ndefine x\ngo_library_check\n", want: false},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got := IsStarlarkBuild(tt.content)
			if got != tt.want {
				t.Errorf("IsStarlarkBuild(%q) = %v, want %v", tt.content, got, tt.want)
			}
		})
	}
}

// TestExtractTargets verifies target extraction from Starlark variables.
func TestExtractTargets(t *testing.T) {
	t.Run("no targets variable", func(t *testing.T) {
		vars := map[string]interface{}{}
		targets, err := extractTargets(vars)
		if err != nil {
			t.Errorf("unexpected error: %v", err)
		}
		if targets != nil {
			t.Errorf("expected nil targets, got %v", targets)
		}
	})

	t.Run("single target", func(t *testing.T) {
		vars := map[string]interface{}{
			"_targets": []interface{}{
				map[string]interface{}{
					"rule":        "py_library",
					"name":        "logic-gates",
					"srcs":        []interface{}{"src/**/*.py"},
					"deps":        []interface{}{"python/transistors"},
					"test_runner": "pytest",
				},
			},
		}
		targets, err := extractTargets(vars)
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if len(targets) != 1 {
			t.Fatalf("expected 1 target, got %d", len(targets))
		}
		if targets[0].Rule != "py_library" {
			t.Errorf("rule = %q, want py_library", targets[0].Rule)
		}
		if targets[0].Name != "logic-gates" {
			t.Errorf("name = %q, want logic-gates", targets[0].Name)
		}
		if len(targets[0].Srcs) != 1 || targets[0].Srcs[0] != "src/**/*.py" {
			t.Errorf("srcs = %v, want [src/**/*.py]", targets[0].Srcs)
		}
		if len(targets[0].Deps) != 1 || targets[0].Deps[0] != "python/transistors" {
			t.Errorf("deps = %v, want [python/transistors]", targets[0].Deps)
		}
		if targets[0].TestRunner != "pytest" {
			t.Errorf("test_runner = %q, want pytest", targets[0].TestRunner)
		}
	})

	t.Run("multiple targets", func(t *testing.T) {
		vars := map[string]interface{}{
			"_targets": []interface{}{
				map[string]interface{}{
					"rule": "go_library",
					"name": "directed-graph",
					"srcs": []interface{}{"*.go"},
					"deps": []interface{}{},
				},
				map[string]interface{}{
					"rule": "go_binary",
					"name": "build-tool",
					"srcs": []interface{}{"*.go", "internal/**/*.go"},
					"deps": []interface{}{"go/directed-graph", "go/progress-bar"},
				},
			},
		}
		targets, err := extractTargets(vars)
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if len(targets) != 2 {
			t.Fatalf("expected 2 targets, got %d", len(targets))
		}
	})

	t.Run("targets not a list", func(t *testing.T) {
		vars := map[string]interface{}{
			"_targets": "not a list",
		}
		_, err := extractTargets(vars)
		if err == nil {
			t.Error("expected error for non-list _targets")
		}
	})
}

func TestEvaluateTypeScriptLibraryNodeRunner(t *testing.T) {
	sourceRoot, err := filepath.Abs(filepath.Join("..", "..", "..", "..", "..", ".."))
	if err != nil {
		t.Fatal(err)
	}
	// A BUILD file is only read inside its repository, so this one gets a
	// temporary repository holding a copy of the real rules.
	repoRoot := t.TempDir()
	rules := filepath.Join("code", "packages", "starlark")
	if err := os.CopyFS(filepath.Join(repoRoot, rules), os.DirFS(filepath.Join(sourceRoot, rules))); err != nil {
		t.Fatal(err)
	}
	buildFile := filepath.Join(repoRoot, "BUILD")
	content := `load("code/packages/starlark/library-rules/typescript_library.star", "ts_library")
_targets = [ts_library(name = "example", test_runner = "node")]
`
	if err := os.WriteFile(buildFile, []byte(content), 0o600); err != nil {
		t.Fatal(err)
	}

	result, err := EvaluateBuildFile(buildFile, filepath.Dir(buildFile), repoRoot, nil)
	if err != nil {
		t.Fatal(err)
	}
	if len(result.Targets) != 1 {
		t.Fatalf("got %d targets, want 1", len(result.Targets))
	}
	target := result.Targets[0]
	if target.Name != "example" || target.TestRunner != "node" {
		t.Fatalf("unexpected target: %+v", target)
	}
	commands := GenerateCommands(target)
	if len(commands) != 3 || commands[1] != "npm run build --silent" {
		t.Fatalf("unexpected commands: %v", commands)
	}
}

// TestGenerateCommands verifies command generation for each rule type.
func TestGenerateCommands(t *testing.T) {
	tests := []struct {
		name    string
		target  Target
		wantLen int
		wantHas string
	}{
		{
			name:    "py_library with pytest",
			target:  Target{Rule: "py_library", TestRunner: "pytest"},
			wantLen: 2,
			wantHas: "pytest",
		},
		{
			name:    "py_library with unittest",
			target:  Target{Rule: "py_library", TestRunner: "unittest"},
			wantLen: 2,
			wantHas: "unittest",
		},
		{
			name:    "go_library",
			target:  Target{Rule: "go_library"},
			wantLen: 3,
			wantHas: "go test",
		},
		{
			name:    "ruby_library",
			target:  Target{Rule: "ruby_library"},
			wantLen: 2,
			wantHas: "bundle",
		},
		{
			name:    "ts_library",
			target:  Target{Rule: "ts_library"},
			wantLen: 2,
			wantHas: "node_modules/vitest/vitest.mjs",
		},
		{
			name:    "ts_library with node runner",
			target:  Target{Rule: "ts_library", TestRunner: "node"},
			wantLen: 3,
			wantHas: "npm run build",
		},
		{
			name:    "rust_library",
			target:  Target{Rule: "rust_library"},
			wantLen: 2,
			wantHas: "cargo",
		},
		{
			name:    "elixir_library",
			target:  Target{Rule: "elixir_library"},
			wantLen: 2,
			wantHas: "mix",
		},
		{
			name:    "perl_library",
			target:  Target{Rule: "perl_library"},
			wantLen: 2,
			wantHas: "prove",
		},
		{
			name:    "unknown rule",
			target:  Target{Rule: "unknown_rule"},
			wantLen: 1,
			wantHas: "Unknown rule",
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			cmds := GenerateCommands(tt.target)
			if len(cmds) != tt.wantLen {
				t.Errorf("got %d commands, want %d: %v", len(cmds), tt.wantLen, cmds)
			}
			found := false
			for _, cmd := range cmds {
				if containsStr(cmd, tt.wantHas) {
					found = true
					break
				}
			}
			if !found {
				t.Errorf("commands %v should contain %q", cmds, tt.wantHas)
			}
		})
	}
}

func containsStr(s, substr string) bool {
	return len(s) >= len(substr) && (s == substr || len(s) > 0 && findSubstring(s, substr))
}

func findSubstring(s, sub string) bool {
	for i := 0; i <= len(s)-len(sub); i++ {
		if s[i:i+len(sub)] == sub {
			return true
		}
	}
	return false
}

// TestGetString verifies safe string extraction from dicts.
func TestGetString(t *testing.T) {
	dict := map[string]interface{}{
		"name":  "foo",
		"count": 42,
	}

	if got := getString(dict, "name"); got != "foo" {
		t.Errorf("getString(name) = %q, want foo", got)
	}
	if got := getString(dict, "missing"); got != "" {
		t.Errorf("getString(missing) = %q, want empty", got)
	}
	if got := getString(dict, "count"); got != "" {
		t.Errorf("getString(count) = %q, want empty (not a string)", got)
	}
}

// TestGetStringList verifies safe string list extraction from dicts.
func TestGetStringList(t *testing.T) {
	dict := map[string]interface{}{
		"srcs":  []interface{}{"a.py", "b.py"},
		"bad":   "not a list",
		"mixed": []interface{}{"a", 42, "b"},
	}

	srcs := getStringList(dict, "srcs")
	if len(srcs) != 2 || srcs[0] != "a.py" || srcs[1] != "b.py" {
		t.Errorf("getStringList(srcs) = %v, want [a.py b.py]", srcs)
	}

	if got := getStringList(dict, "missing"); got != nil {
		t.Errorf("getStringList(missing) = %v, want nil", got)
	}

	if got := getStringList(dict, "bad"); got != nil {
		t.Errorf("getStringList(bad) = %v, want nil", got)
	}

	// Mixed list should only include strings.
	mixed := getStringList(dict, "mixed")
	if len(mixed) != 2 || mixed[0] != "a" || mixed[1] != "b" {
		t.Errorf("getStringList(mixed) = %v, want [a b]", mixed)
	}
}
