package executor

// The progress bar and the prune warning are the two places the executor
// prints a package's name or path itself (#22687).

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	progress "github.com/adhithyan15/coding-adventures/code/packages/go/progress-bar"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cache"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

const hostileName = "x\n::error::LF\r::stop-commands::CR ##[error]LEGACY"

// assertInert splits output where the runner does (CR or LF) and rejects both
// command spellings.
func assertInert(t *testing.T, output string) {
	t.Helper()
	for _, line := range strings.FieldsFunc(output, func(r rune) bool { return r == '\r' || r == '\n' }) {
		if strings.HasPrefix(strings.TrimSpace(line), "::") || strings.Contains(line, "##[") {
			t.Errorf("the runner would obey %q", line)
		}
	}
}

func TestProgressBarCannotIssueCommands(t *testing.T) {
	pkg := discovery.Package{Name: hostileName, Path: t.TempDir(), Language: "python", BuildCommands: []string{"exit 0"}}
	graph := directedgraph.New()
	graph.AddNode(pkg.Name)
	var bar bytes.Buffer
	tracker := progress.New(1, &bar, "")
	tracker.Start()
	ExecuteBuilds([]discovery.Package{pkg}, graph, cache.New(), map[string]string{}, map[string]string{}, true, false, 1, nil, tracker, false)
	tracker.Stop()
	if !strings.Contains(bar.String(), `Building: x\n:\:error:\:LF`) {
		t.Fatalf("the bar did not name the package:\n%q", bar.String())
	}
	assertInert(t, bar.String())
}

func TestPruneWarningCannotIssueCommands(t *testing.T) {
	// The directory's own name is ordinary (so this runs on Windows); the
	// hostile text arrives in the removal error, which quotes the path.
	root := filepath.Join(t.TempDir(), "p##[error]q")
	if err := os.MkdirAll(filepath.Join(root, "target"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "Cargo.toml"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	original := removeAll
	removeAll = func(string) error { return errors.New("denied " + hostileName) }
	defer func() { removeAll = original }()
	sink, err := os.Create(filepath.Join(t.TempDir(), "stderr"))
	if err != nil {
		t.Fatal(err)
	}
	stderr := os.Stderr
	os.Stderr = sink
	graph := directedgraph.New()
	graph.AddNode("rust/p")
	pruneLeafCargoTarget(discovery.Package{Name: "rust/p", Path: root}, graph)
	os.Stderr = stderr
	sink.Close()
	output, err := os.ReadFile(sink.Name())
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(output), "Warning: could not prune ") {
		t.Fatalf("no warning: %q", output)
	}
	assertInert(t, string(output))
}
