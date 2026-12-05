// Command self-corpus-runner replays the shared 85-case TF01 self-corpus
// (`code/specs/fixtures/test-bootstrap-v1/cases.tfv`) through harness.RunMain.
//
//	go run ./cmd/self-corpus-runner
//	go run ./cmd/self-corpus-runner --seed 42
//	go run ./cmd/self-corpus-runner --sabotage always-pass
package main

import (
	"fmt"
	"io"
	"os"
	"path/filepath"

	"github.com/adhithyan15/coding-adventures/code/packages/go/test-bootstrap/harness"
)

func findSelfCorpus() (string, error) {
	starts := make([]string, 0, 2)
	if wd, err := os.Getwd(); err == nil {
		starts = append(starts, wd)
	}
	if exe, err := os.Executable(); err == nil {
		starts = append(starts, filepath.Dir(exe))
	}
	for _, start := range starts {
		dir := start
		for {
			candidate := filepath.Join(dir, "code", "specs", "fixtures", "test-bootstrap-v1", "cases.tfv")
			if info, err := os.Stat(candidate); err == nil && !info.IsDir() {
				return candidate, nil
			}
			parent := filepath.Dir(dir)
			if parent == dir {
				break
			}
			dir = parent
		}
	}
	return "", fmt.Errorf("could not locate code/specs/fixtures/test-bootstrap-v1/cases.tfv")
}

func run(args []string, stdout, stderr io.Writer) int {
	if _, err := harness.ParseArgs(args); err != nil {
		return harness.RunMainWithIO(harness.NewSuite(), args, stdout, stderr)
	}
	path, err := findSelfCorpus()
	if err != nil {
		_, _ = fmt.Fprintf(stderr, "self-corpus-runner: %v\n", err)
		return 1
	}
	data, err := os.ReadFile(path)
	if err != nil {
		_, _ = fmt.Fprintf(stderr, "self-corpus-runner: read %s: %v\n", path, err)
		return 1
	}
	suite, err := harness.EvaluateSelfCorpus(string(data))
	if err != nil {
		_, _ = fmt.Fprintf(stderr, "self-corpus-runner: parse %s: %v\n", path, err)
		return 1
	}
	return harness.RunMainWithIO(suite, args, stdout, stderr)
}

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}
