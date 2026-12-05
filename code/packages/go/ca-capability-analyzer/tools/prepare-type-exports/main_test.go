package main

import (
	"bytes"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestRunPreparesBundleAndReportsStatus(t *testing.T) {
	root := physicalTestDir(t)
	if err := os.WriteFile(filepath.Join(root, "go.mod"), []byte("module example.com/code/packages/go/prepare-command\n\ngo 1.23\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "plain.go"), []byte("package fixture\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	parent := privateTestDir(t)
	goTool := filepath.Join(runtime.GOROOT(), "bin", "go")
	if runtime.GOOS == "windows" {
		goTool += ".exe"
	}
	var stdout, stderr bytes.Buffer
	args := []string{"--dir", root, "--out", filepath.Join(parent, "exports"), "--go", goTool}
	if code := run(args, &stdout, &stderr); code != 0 {
		t.Fatalf("prepare command failed: exit=%d stdout=%q stderr=%q", code, stdout.String(), stderr.String())
	}
	if !strings.Contains(stdout.String(), "prepared standard-library exports") || stderr.Len() != 0 {
		t.Fatalf("unexpected command output: stdout=%q stderr=%q", stdout.String(), stderr.String())
	}
	if _, err := os.Stat(filepath.Join(parent, "exports", "manifest.json")); err != nil {
		t.Fatalf("bundle manifest was not written: %v", err)
	}
}

func privateTestDir(t *testing.T) string {
	t.Helper()
	dir := physicalTestDir(t)
	if runtime.GOOS != "windows" {
		if err := os.Chmod(dir, 0o700); err != nil {
			t.Fatal(err)
		}
	}
	return dir
}

func TestRunSeparatesArgumentAndPreparationErrors(t *testing.T) {
	var stdout, stderr bytes.Buffer
	if code := run([]string{"--unknown"}, &stdout, &stderr); code != 2 || !strings.Contains(stderr.String(), "flag provided but not defined") {
		t.Fatalf("argument error = %d %q", code, stderr.String())
	}
	stdout.Reset()
	stderr.Reset()
	if code := run([]string{"--dir", physicalTestDir(t), "--out", filepath.Join(physicalTestDir(t), "exports")}, &stdout, &stderr); code != 1 || !strings.Contains(stderr.String(), "pinned Go executable is required") {
		t.Fatalf("preparation error = %d %q", code, stderr.String())
	}
	stdout.Reset()
	stderr.Reset()
	if code := run([]string{"--help"}, &stdout, &stderr); code != 0 || !strings.Contains(stderr.String(), "fresh private output directory") {
		t.Fatalf("help = %d %q", code, stderr.String())
	}
}
