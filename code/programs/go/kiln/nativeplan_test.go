package main

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

func makeNativePackage(t *testing.T, build string) string {
	t.Helper()
	root := t.TempDir()
	write := func(name, body string) {
		t.Helper()
		p := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("demo/BUILD", build)
	write("demo/main.go", "package main\n")
	write("demo/testdata.txt", "test data\n")
	write("demo/tests/test.go", "package tests\n")
	write("demo/.build/cache", "ignored\n")
	write("demo/child/BUILD", "kiln 1\nchild:\n")
	write("demo/child/secret.go", "package child\n")
	write("demo/lib/child/BUILD", "kiln 1\nchild:\n")
	write("demo/lib/child/secret.go", "package child\n")
	write("demo/lib/sibling.go", "package lib\n")
	return root
}

func sourceForTest(root string) source.Source { return source.NewFolder(root) }

func TestNativeNestedBoundaryMatchesExactAncestors(t *testing.T) {
	boundaries := map[string]bool{"nested": true, "other/deep": true}
	for _, tc := range []struct {
		name string
		want bool
	}{
		{"nested", true},
		{"nested/file.txt", true},
		{"nested/deep/file.txt", true},
		{"nested//file.txt", true},
		{"nested/../outside.txt", true}, // preserve prefix semantics, never clean paths here
		{"nested-neighbor/file.txt", false},
		{"other/deep", true},
		{"other/deep/file.txt", true},
		{"other/deeper/file.txt", false},
		{"other", false},
		{"input.txt", false},
		{"", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := nativeNestedPackageContains(tc.name, boundaries); got != tc.want {
				t.Fatalf("nested boundary for %q = %v, want %v", tc.name, got, tc.want)
			}
		})
	}
	if nativeNestedPackageContains("nested/file.txt", nil) {
		t.Fatal("nil boundary map excluded a file")
	}
	// The old scan used map keys, not values. Retain that membership contract.
	if !nativeNestedPackageContains("nested/file.txt", map[string]bool{"nested": false}) {
		t.Fatal("boundary membership depended on its map value")
	}
}

func TestNativePlanParsesStructuralActions(t *testing.T) {
	build := `# hello
kiln 1

app:
  inputs: ("*.go" "testdata.txt")
  test-inputs: tests/**
  tools: (go)
  outputs: (bin/app)
  build:
    go build "-ldflags=-s -w" -o bin/app .
    mkdir bin
    copy main.go bin/main.go
    remove temp.out
    write generated.txt "hello world"
  test:
    go test "./..." "#literal" "&&"
`
	root := makeNativePackage(t, build)
	plan, err := (nativePlanner{source: sourceForTest(root)}).Plan("demo")
	if err != nil {
		t.Fatal(err)
	}
	if plan.Status != "unresolved-structural" || plan.Schema != 1 || plan.Target != "app" {
		t.Fatalf("unexpected plan: %#v", plan)
	}
	if !reflect.DeepEqual(plan.Inputs, []string{"main.go", "testdata.txt"}) {
		t.Fatalf("inputs = %#v", plan.Inputs)
	}
	if len(plan.Phases) != 2 || plan.Phases[0].Name != "build" || plan.Phases[1].Name != "test" {
		t.Fatalf("phases = %#v", plan.Phases)
	}
	if !reflect.DeepEqual(plan.Phases[1].DependsOn, []string{"app:build"}) {
		t.Fatalf("test dependency = %#v", plan.Phases[1].DependsOn)
	}
	if !reflect.DeepEqual(plan.Phases[1].Inputs, []string{"main.go", "testdata.txt", "tests/test.go"}) {
		t.Fatalf("test phase inputs = %#v", plan.Phases[1].Inputs)
	}
	if !reflect.DeepEqual(plan.Phases[0].Outputs, []string{"bin/app"}) || plan.Phases[1].Outputs == nil || len(plan.Phases[1].Outputs) != 0 {
		t.Fatalf("phase outputs = %#v / %#v", plan.Phases[0].Outputs, plan.Phases[1].Outputs)
	}
	if got := plan.Phases[0].Steps[0].Argv; !reflect.DeepEqual(got, []string{"build", "-ldflags=-s -w", "-o", "bin/app", "."}) {
		t.Fatalf("quoted argv = %#v", got)
	}
	if got := plan.Phases[1].Steps[0].Argv; !reflect.DeepEqual(got, []string{"test", "./...", "#literal", "&&"}) {
		t.Fatalf("test argv = %#v", got)
	}
	if plan.Phases[0].Steps[1].Kind != "builtin" || plan.Phases[0].Steps[1].Name != "mkdir" {
		t.Fatalf("builtin = %#v", plan.Phases[0].Steps[1])
	}
	if got := []string{plan.Phases[0].Steps[2].Name, plan.Phases[0].Steps[3].Name, plan.Phases[0].Steps[4].Name}; !reflect.DeepEqual(got, []string{"copy", "remove", "write"}) {
		t.Fatalf("remaining builtins = %#v", got)
	}
	if !reflect.DeepEqual(plan.Phases[0].Steps[4].Argv, []string{"generated.txt", "hello world"}) {
		t.Fatalf("write operands = %#v", plan.Phases[0].Steps[4].Argv)
	}
}

func TestNativePlanDefaultAndExplicitEmptyInputs(t *testing.T) {
	for _, tc := range []struct {
		name, fields string
		want         []string
	}{
		{"default", "", []string{"BUILD", "lib/sibling.go", "main.go", "testdata.txt", "tests/test.go"}},
		{"empty", "  inputs: ()\n", []string{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := makeNativePackage(t, "kiln 1\napp:\n"+tc.fields)
			plan, err := (nativePlanner{source: sourceForTest(root)}).Plan("demo")
			if err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(plan.Inputs, tc.want) {
				t.Fatalf("inputs = %#v, want %#v", plan.Inputs, tc.want)
			}
			if len(plan.Phases) != 1 || plan.Phases[0].Name != "build" {
				t.Fatalf("missing mandatory build phase: %#v", plan.Phases)
			}
		})
	}
}

func TestNativePlanTextNormalizationAndDeterminism(t *testing.T) {
	base := "kiln 1\napp:\n  tools: go\n  build:\n    go test ./..."
	variants := []string{base, "# comment\r\nkiln 1\r\napp:\r\n  tools: go\r\n  build:\r\n    go test ./...\r\n", "# comment\n\nk iln 1\n"}
	root := makeNativePackage(t, base)
	want, err := (nativePlanner{source: sourceForTest(root)}).Plan("demo")
	if err != nil {
		t.Fatal(err)
	}
	for _, input := range variants[:2] {
		if _, err := normalizeNativeText([]byte(input)); err != nil {
			t.Fatal(err)
		}
		other := makeNativePackage(t, input)
		got, err := (nativePlanner{source: sourceForTest(other)}).Plan("demo")
		if err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(got, want) {
			t.Fatalf("plan differs after whitespace normalization:\n%#v\n%#v", got, want)
		}
	}
	if hasNativeMarker(variants[2]) {
		t.Fatal("invalid marker accepted")
	}
}

func TestNativePlanRejectsUnsupportedAndUnsafeInputs(t *testing.T) {
	cases := []struct{ name, build, want string }{
		{"unknown field", "kiln 1\napp:\n  env: X\n", "unsupported field"},
		{"undeclared tool", "kiln 1\napp:\n  build:\n    go test ./...\n", "not declared"},
		{"builtin shadow", "kiln 1\napp:\n  tools: copy\n", "cannot be declared"},
		{"interpolation", "kiln 1\napp:\n  tools: go\n  build:\n    go \"$HOME\"\n", "interpolation"},
		{"path traversal", "kiln 1\napp:\n  outputs: ../outside\n", "escapes"},
		{"windows path", `kiln 1
app:
  outputs: "C:/outside"
`, "portable"},
		{"device path", "kiln 1\napp:\n  outputs: CON.txt\n", "reserved Windows"},
		{"test inputs require test", "kiln 1\napp:\n  test-inputs: tests/**\n", "requires a test phase"},
		{"unquoted write text", "kiln 1\napp:\n  build:\n    write out hello\n", "must be quoted"},
		{"shell syntax", "kiln 1\napp:\n  tools: go\n  build:\n    go test ./... && echo bad\n", "invalid token"},
		{"fetch unsupported", "kiln 1\napp:\n  fetch:\n    go test ./...\n", "unsupported phase"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := makeNativePackage(t, tc.build)
			_, err := (nativePlanner{source: sourceForTest(root)}).Plan("demo")
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("error = %v, want %q", err, tc.want)
			}
		})
	}
}

func TestNativePlanRejectsPlatformOverlayAndSupportsRootPackage(t *testing.T) {
	root := makeNativePackage(t, "kiln 1\napp:\n")
	if err := os.WriteFile(filepath.Join(root, "demo", "BUILD_windows"), []byte("echo old\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := (nativePlanner{source: sourceForTest(root)}).Plan("demo"); err == nil || !strings.Contains(err.Error(), "overlay") {
		t.Fatalf("overlay error = %v", err)
	}
	root = t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "BUILD"), []byte("kiln 1\napp:\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := (nativePlanner{source: sourceForTest(root)}).Plan("."); err != nil {
		t.Fatalf("root package: %v", err)
	}
}

func TestNativePlanPreflightAndAtomicCLIOutput(t *testing.T) {
	for _, input := range [][]byte{{0xef, 0xbb, 0xbf, 'x'}, {'x', 0}, {'x', '\r'}, {'\t', 'x'}} {
		if _, err := normalizeNativeText(input); err == nil {
			t.Fatalf("accepted hostile bytes %q", input)
		}
	}
	if err := validateNativePath("demo\nforged diagnostic"); err == nil {
		t.Fatal("accepted control character in path")
	}
	if hasNativeMarker("kiln 1 \napp:\n") {
		t.Fatal("accepted whitespace after the version marker")
	}
	root := makeNativePackage(t, "kiln 1\napp:\n  outputs: ../bad\n")
	var out, stderr bytes.Buffer
	if code := run([]string{"plan", "--root", root, "--package", "demo"}, &out, &stderr); code == 0 {
		t.Fatal("invalid plan succeeded")
	}
	if out.Len() != 0 {
		t.Fatalf("failed plan emitted partial JSON %q", out.String())
	}
	root = makeNativePackage(t, "kiln 1\napp:\n")
	out.Reset()
	stderr.Reset()
	if code := run([]string{"plan", "--root", root, "--package", "demo"}, &out, &stderr); code != 0 {
		t.Fatalf("CLI failed: %s", stderr.String())
	}
	var plan NativePlan
	if err := json.Unmarshal(out.Bytes(), &plan); err != nil {
		t.Fatalf("invalid JSON: %v", err)
	}
}
