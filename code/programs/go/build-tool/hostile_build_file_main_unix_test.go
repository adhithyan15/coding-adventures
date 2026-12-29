//go:build unix

package main

import (
	"flag"
	"io"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
	"time"
)

// The whole tool stops, naming the file, on a BUILD that is a pipe or a link
// to a device. Before, the first hung and the second ran out of memory.
func TestRunRefusesHostileBuildFiles(t *testing.T) {
	for kind, create := range map[string]func(path string) error{
		"fifo":             func(path string) error { return syscall.Mkfifo(path, 0o644) },
		"link to dev zero": func(path string) error { return os.Symlink("/dev/zero", path) },
	} {
		for _, front := range []string{"BUILD", "BUILD_windows"} {
			t.Run(kind+"/"+front, func(t *testing.T) {
				root := t.TempDir()
				dir := filepath.Join(root, "code", "packages", "python", "demo")
				for _, path := range []string{dir, filepath.Join(root, ".git")} {
					if err := os.MkdirAll(path, 0o755); err != nil {
						t.Fatal(err)
					}
				}
				if front != "BUILD" {
					if err := os.WriteFile(filepath.Join(dir, "BUILD"), []byte("echo ok\n"), 0o644); err != nil {
						t.Fatal(err)
					}
				}
				if err := create(filepath.Join(dir, front)); err != nil {
					t.Fatal(err)
				}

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
				said := make(chan string)
				go func() {
					data, _ := io.ReadAll(reader)
					said <- string(data)
				}()
				done := make(chan int, 1)
				go func() { done <- run() }()
				select {
				case code := <-done:
					writer.Close()
					message := <-said
					if code != 1 || !strings.Contains(message, filepath.Join("demo", front)) {
						t.Fatalf("exit %d, stderr %q; want 1 naming %s", code, message, front)
					}
				case <-time.After(60 * time.Second):
					t.Fatal("the tool hung")
				}
			})
		}
	}
}
