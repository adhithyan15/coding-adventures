package pilothost

import (
	"context"
	"os"
	"runtime"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

func TestOlderScrubsTheRunnersVariables(t *testing.T) {
	got := scrubbed([]string{"PATH=/bin", "GITHUB_ENV=/e", "github_path=/p", "ACTIONS_RUNTIME_TOKEN=t",
		"RUNNER_TEMP=/r", "MY_TOKEN=x", "A_SECRET=y", "GIT_DIR=/d", "node_options=old", "HOME=/h"},
		[]kp.Env{{Name: "NODE_OPTIONS", Value: "new"}})
	if want := "PATH=/bin HOME=/h NODE_OPTIONS=new"; strings.Join(got, " ") != want {
		t.Fatal(got)
	}
}

func TestOlderStopsAtTheFirstFailureAndReadsTheFiles(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the lines below are for a POSIX shell")
	}
	root := t.TempDir()
	env := func(report, coverage string) []kp.Env {
		return []kp.Env{{Name: "R", Value: report}}
	}
	out, err := Older{Root: root}.Run(context.Background(), ".",
		[]string{`echo hi > "$R"`, "echo why; exit 3", "touch never"}, env)
	if err != nil || out.Passed || string(out.Report) != "hi\n" || out.Coverage != nil || !strings.Contains(out.Tail, "why") {
		t.Fatalf("%+v %v", out, err)
	}
	if _, err := os.Stat(root + "/never"); err == nil {
		t.Fatal("a line after a failure ran")
	}
}

// A line can leave a link or a pipe where its report should be (CWE-59).  A
// link is refused, and nothing waits for a pipe's writer.
func TestCWE59_ReadLeftTakesOnlyARegularFile(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("the lines below are for a POSIX shell")
	}
	for _, line := range []string{`ln -s /etc/hostname "$R"`, `mkfifo "$R"`, `mkdir "$R"`} {
		_, err := Older{Root: t.TempDir()}.Run(context.Background(), ".", []string{line},
			func(report, _ string) []kp.Env { return []kp.Env{{Name: "R", Value: report}} })
		if err == nil {
			t.Error(line + ": read")
		}
	}
}
