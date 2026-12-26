package main

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"strings"
	"testing"
)

func TestChildEnvironmentHasNoAmbientSelectionState(t *testing.T) {
	t.Setenv("GITHUB_TOKEN", "unit-test-secret")
	t.Setenv("GOFLAGS", "unreviewed-flags")
	env := childEnvironment("/workspace", "/scratch")
	for _, item := range env {
		if strings.HasPrefix(item, "GITHUB_TOKEN=") || strings.HasPrefix(item, "GOFLAGS=") {
			t.Fatal("ambient value reached the child")
		}
	}
	for _, required := range []string{"GOTOOLCHAIN=local", "CGO_ENABLED=0", "GOPROXY=off", "GOWORK=off"} {
		found := false
		for _, item := range env {
			found = found || item == required
		}
		if !found {
			t.Fatalf("missing %s", required)
		}
	}
}

func TestCopyToolIsExclusiveAndPreservesBytes(t *testing.T) {
	root := t.TempDir()
	source, destination := filepath.Join(root, "source"), filepath.Join(root, "destination")
	if err := os.WriteFile(source, []byte("declared bytes"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := copyTool(source, destination); err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(destination)
	if err != nil || string(data) != "declared bytes" {
		t.Fatalf("copy bytes: %q %v", data, err)
	}
	if err := copyTool(source, destination); err == nil {
		t.Fatal("existing executable was overwritten")
	}
	if err := copyTool(filepath.Join(root, "missing"), destination); err == nil {
		t.Fatal("missing tool accepted")
	}
}

func TestFixedBuildAndTestProtocol(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("the pilot host driver is Linux-only")
	}
	root, tools, temp := t.TempDir(), t.TempDir(), t.TempDir()
	if err := os.Mkdir(filepath.Join(root, "sdk"), 0o700); err != nil {
		t.Fatal(err)
	}
	// These scripts test the HOST adapter's argument protocol. They are not
	// native tools and make no compiler or sandbox qualification claim.
	for _, tool := range sdkTools {
		if err := os.WriteFile(filepath.Join(tools, tool), []byte("unit tool"), 0o500); err != nil {
			t.Fatal(err)
		}
	}
	goScript := "#!/bin/sh\n[ \"$1\" = test ] && [ \"$2\" = -c ] && [ \"$3\" = -cover ] && [ \"$7\" = . ]\n"
	if err := os.WriteFile(filepath.Join(tools, "go"), []byte(goScript), 0o500); err != nil {
		t.Fatal(err)
	}
	if err := build(root, tools, temp); err != nil {
		t.Fatal(err)
	}
	if err := build(root, "relative", temp); err == nil {
		t.Fatal("relative tool directory accepted")
	}
	if err := build(root, tools, temp); err == nil {
		t.Fatal("existing staged SDK accepted")
	}
	if err := test(root, temp); err == nil {
		t.Fatal("missing product accepted")
	}
	testScript := "#!/bin/sh\n[ \"$1\" = -test.v ] && [ \"$2\" = -test.count=1 ]\n"
	if err := os.WriteFile(filepath.Join(root, "bitset.test"), []byte(testScript), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := test(root, temp); err != nil {
		t.Fatal(err)
	}
	t.Chdir(root)
	t.Setenv("TMPDIR", temp)
	if err := run([]string{"test"}); err != nil {
		t.Fatal(err)
	}
	if err := run([]string{"build"}); err == nil {
		t.Fatal("repeated build into existing SDK accepted")
	}
}

func TestRunRefusesUnknownOperationsAndMissingTemp(t *testing.T) {
	for _, args := range [][]string{nil, {"unknown"}, {"build", "extra"}} {
		if err := run(args); err == nil {
			t.Fatalf("accepted %v", args)
		}
	}
	t.Setenv("TMPDIR", "relative")
	if err := run([]string{"build"}); err == nil {
		t.Fatal("relative temporary directory accepted")
	}
	if !reflect.DeepEqual(sdkTools, []string{"asm", "compile", "cover", "link", "vet"}) {
		t.Fatal("tool roster changed without updating its protocol")
	}
}

// TestStageErrorNamesTheToolAndKeepsTheCause checks the error that replaced
// fmt.Errorf("stage %s: %w", ...): the same text, and the cause still
// reachable through errors.Is.
func TestStageErrorNamesTheToolAndKeepsTheCause(t *testing.T) {
	root, tools, temp := t.TempDir(), t.TempDir(), t.TempDir()
	if err := os.Mkdir(filepath.Join(root, "sdk"), 0o700); err != nil {
		t.Fatal(err)
	}
	// The tool directory is empty, so the first SDK tool cannot be opened.
	err := build(root, tools, temp)
	var stage *stageError
	if !errors.As(err, &stage) || stage.tool != sdkTools[0] {
		t.Fatalf("want a stageError for %s, got %T %v", sdkTools[0], err, err)
	}
	if !errors.Is(err, fs.ErrNotExist) {
		t.Fatalf("cause lost: %v", err)
	}
	want := "stage " + sdkTools[0] + ": " + errors.Unwrap(err).Error()
	if err.Error() != want {
		t.Fatalf("text %q, want %q", err.Error(), want)
	}
}
