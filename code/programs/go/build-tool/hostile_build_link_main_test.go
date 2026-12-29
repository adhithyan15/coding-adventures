package main

// The repro of issue #24152, through the front door: a committed
// `BUILD -> /dev/zero` must stop the run with a message naming the file, not
// read until the machine is out of memory. The run is a child process with a
// deadline, so a regression is killed rather than taking the tests with it.

import (
	"context"
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

// runBounded runs the build tool in a child process and returns its exit
// error and everything it printed.
func runBounded(t *testing.T, args ...string) (error, string) {
	t.Helper()
	encoded, err := json.Marshal(args)
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestBuildToolPlanProcessHelper$")
	cmd.Env = append(os.Environ(), planProcessArgsEnv+"="+string(encoded))
	out, err := cmd.CombinedOutput()
	if ctx.Err() != nil {
		t.Fatalf("the run did not end: %v\n%.2000s", ctx.Err(), out)
	}
	return err, string(out)
}

func TestRunRefusesAFileLinkedToADevice(t *testing.T) {
	if _, err := os.Stat("/dev/zero"); err != nil {
		t.Skip("no /dev/zero here")
	}
	const pkg = "code/packages/python/demo/"
	for name, hostile := range map[string]string{
		"BUILD, read by discovery":        pkg + "BUILD",
		"a script, read by the validator": pkg + "tools/x.sh",
		"a Rust source, likewise":         pkg + "src/lib.rs",
	} {
		t.Run(name, func(t *testing.T) {
			root := fixtureRepo(t, map[string]string{
				pkg + "BUILD":      "echo hi\n",
				pkg + "tools/x.sh": "echo hi\n",
				pkg + "src/lib.rs": "\n",
			})
			args := []string{"-root", root, "-force", "-dry-run", "-validate-build-files"}
			if err, out := runBounded(t, args...); err != nil {
				t.Fatalf("control: ordinary files were rejected: %v\n%s", err, out)
			}
			path := filepath.Join(root, filepath.FromSlash(hostile))
			if err := os.Remove(path); err != nil {
				t.Fatal(err)
			}
			if err := os.Symlink("/dev/zero", path); err != nil {
				t.Skipf("cannot create a symlink here: %v", err)
			}
			err, out := runBounded(t, args...)
			if err == nil || !strings.Contains(out, hostile) {
				t.Fatalf("want a failure naming %s, got %v:\n%.2000s", hostile, err, out)
			}
		})
	}
}
