package executor

import (
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func TestRunPackageRunsOnlyThatPackage(t *testing.T) {
	run := func(command string) string {
		return RunPackage(discovery.Package{
			Name: "go/x", Path: t.TempDir(), Language: "go", BuildCommands: []string{command},
		}).Status
	}
	if got := run("echo ok"); got != "built" {
		t.Errorf("passing BUILD: %s", got)
	}
	if got := run("exit 3"); got != "failed" {
		t.Errorf("failing BUILD: %s", got)
	}
}
