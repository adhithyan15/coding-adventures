package main

import (
	"flag"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// The default run refuses a declared dependency that names no package, and
// accepts the same tree once the name is right (#24274).
func TestRunRefusesAnUnresolvedBuildToolDep(t *testing.T) {
	root := t.TempDir()
	write := func(rel, text string) {
		path := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("code/packages/python/base/BUILD", "echo base\n")
	runTool := func(declared string) (int, string) {
		write("code/packages/python/user/BUILD", "# build-tool: deps="+declared+"\necho user\n")
		originalArgs, originalFlags, originalStderr := os.Args, flag.CommandLine, os.Stderr
		reader, writer, err := os.Pipe()
		if err != nil {
			t.Fatal(err)
		}
		defer func() {
			os.Args, flag.CommandLine, os.Stderr = originalArgs, originalFlags, originalStderr
			reader.Close()
		}()
		flag.CommandLine = flag.NewFlagSet("build-tool-test", flag.ContinueOnError)
		os.Args = []string{"build-tool", "-root", root, "-force", "-dry-run", "-validate-build-files=false"}
		os.Stderr = writer
		done := make(chan string)
		go func() {
			said, _ := io.ReadAll(reader)
			done <- string(said)
		}()
		code := run()
		writer.Close()
		return code, <-done
	}

	code, said := runTool("python/renamed")
	if code != 1 || !strings.Contains(said, "python/user (BUILD): python/renamed\n") {
		t.Fatalf("exit %d, stderr %q", code, said)
	}
	if code, said = runTool("python/base"); code != 0 {
		t.Fatalf("exit %d, stderr %q", code, said)
	}
}
