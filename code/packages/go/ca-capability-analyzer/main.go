package main

// main.go exposes the complete two-scope analyzer to build recipes. The
// optional type-export path is explicit: without it, network effects that need
// imported types remain coarse and non-passing.

import (
	"flag"
	"fmt"
	"io"
	"os"
)

func run(dir string, verbose bool, stdout, stderr io.Writer) int {
	return runWithTypeExports(dir, "", verbose, stdout, stderr)
}

// runWithTypeExports is the testable CLI core. It always evaluates both
// production and test scopes and returns one exit code for the complete check.
func runWithTypeExports(dir, bundle string, verbose bool, stdout, stderr io.Writer) int {
	var scopes *ScopedAnalysisResult
	var err error
	if bundle == "" {
		scopes, err = AnalyzeScopes(dir)
	} else {
		scopes, err = AnalyzeScopesWithTypeExports(dir, bundle)
	}
	if err != nil {
		fmt.Fprintf(stderr, "ca-capability-analyzer: %v\n", err)
		return 2
	}
	for _, scoped := range []struct {
		name   string
		result AnalysisResult
	}{{"production", scopes.Production}, {"tests", scopes.Tests}} {
		for _, parseErr := range scoped.result.ParseErrors {
			fmt.Fprintf(stderr, "ca-capability-analyzer: %s warning: %s\n", scoped.name, parseErr)
		}
		for _, analysisErr := range scoped.result.Errors {
			fmt.Fprintf(stderr, "ca-capability-analyzer: %s: %s\n", scoped.name, analysisErr)
		}
		if verbose || !scoped.result.Passed() {
			if len(scoped.result.Detected) > 0 {
				fmt.Fprintf(stdout, "Detected capabilities (%s scope):\n", scoped.name)
				for _, d := range scoped.result.Detected {
					fmt.Fprintf(stdout, "  %s:%d: %s (%s)\n", d.File, d.Line, d.Capability, d.Evidence)
				}
			}
			if len(scoped.result.Banned) > 0 {
				fmt.Fprintf(stdout, "Banned constructs (%s scope):\n", scoped.name)
				for _, b := range scoped.result.Banned {
					fmt.Fprintf(stdout, "  %s:%d: %s\n", b.File, b.Line, b.Kind)
				}
			}
		}
		for _, violation := range scoped.result.Violations {
			fmt.Fprintf(stdout, "%s: %s\n", scoped.name, violation.Format())
		}
	}
	if len(scopes.Production.Errors)+len(scopes.Tests.Errors) > 0 {
		return 2
	}
	if !scopes.Passed() {
		return 1
	}
	if verbose {
		fmt.Fprintf(stdout, "ca-capability-analyzer: %s passed (production and tests)\n", scopes.Dir)
	}
	return 0
}

func main() {
	dir := flag.String("dir", ".", "path to Go package directory to analyze")
	verbose := flag.Bool("verbose", false, "show detected capabilities even when passing")
	bundle := flag.String("type-exports", "", "validated offline standard-library export bundle")
	flag.Parse()
	os.Exit(runWithTypeExports(*dir, *bundle, *verbose, os.Stdout, os.Stderr))
}
