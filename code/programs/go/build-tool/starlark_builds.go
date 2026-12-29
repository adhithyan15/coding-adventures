package main

import (
	"errors"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/logtext"
	starlarkeval "github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/starlark"
)

// starlarkPanic is an evaluation that panicked in one package's BUILD file.
type starlarkPanic struct {
	name string
	err  *starlarkeval.PanicError
}

// starlarkEvalCode names the failure of a BUILD file that is Starlark and
// does not evaluate. It appears in logs and in the report's Reason column.
const starlarkEvalCode = "STARLARK_EVAL_FAILED"

// starlarkFailure is the one-line, log-safe account of such a BUILD: the code,
// the file relative to the repository and the first line of the error.
func starlarkFailure(repoRoot, pkgPath string, err error) error {
	file := filepath.Join(pkgPath, "BUILD")
	if rel, relErr := filepath.Rel(repoRoot, file); relErr == nil {
		file = rel
	}
	// The evaluator's own prefix repeats the file as an absolute path.
	if cause := errors.Unwrap(err); cause != nil {
		err = cause
	}
	first, _, _ := strings.Cut(strings.TrimSpace(err.Error()), "\n")
	return errors.New(logtext.Inert(starlarkEvalCode + ": " + filepath.ToSlash(file) + ": " + first))
}

// evaluateStarlarkBuilds replaces the raw lines of every Starlark BUILD file
// with the commands its rule generates. It is the one place this happens, so
// that a normal build and the clean-checkout consumer check (CI-S26) cannot
// run the same package differently.
//
//	evaluation          the package's commands
//	-----------------   ------------------------------------------------
//	targets declared    generated from the first target
//	no target           the file's lines, run as shell
//	error               none, and EvalError is set: the package fails if it
//	                    would run. failed hears about it
//	panic               the walk stops and the panic is returned
//
// A file that looks like Starlark is never run as shell because it does not
// evaluate: a typo would otherwise turn a declaration into a script, which can
// even pass (issue #24203).
//
// It returns how many packages took generated commands.
func evaluateStarlarkBuilds(packages []discovery.Package, repoRoot string, ci bool, failed func(name string, err error)) (int, *starlarkPanic) {
	count := 0
	buildContext := starlarkeval.BuildContext(runtime.GOOS, runtime.GOARCH, runtime.NumCPU(), ci, repoRoot)
	for i := range packages {
		pkg := &packages[i]
		if !starlarkeval.IsStarlarkBuild(pkg.BuildContent) {
			continue
		}
		pkg.IsStarlark = true
		result, err := starlarkeval.EvaluateBuildFile(
			filepath.Join(pkg.Path, "BUILD"),
			pkg.Path,
			repoRoot,
			buildContext,
		)
		var panicked *starlarkeval.PanicError
		if errors.As(err, &panicked) {
			return count, &starlarkPanic{pkg.Name, panicked}
		}
		if err != nil {
			failure := starlarkFailure(repoRoot, pkg.Path, err)
			// IsStarlark stays true, so no later step re-reads the file
			// as shell lines.
			pkg.EvalError = failure.Error()
			pkg.BuildCommands = nil
			failed(pkg.Name, failure)
			continue
		}

		if len(result.Targets) > 0 {
			// Use the first target's metadata (most BUILD files have one target).
			t := result.Targets[0]
			pkg.DeclaredSrcs = t.Srcs
			pkg.DeclaredDeps = t.Deps
			pkg.BuildCommands = starlarkeval.GenerateCommands(t)
			count++
		} else {
			// Evaluated cleanly but declared no targets, so BuildCommands is
			// still the raw file lines — which the executor runs through the
			// shell exactly as for a shell BUILD. Drop the Starlark label to
			// match: keeping it exempts those lines from the shell-shape
			// checks in the validator.
			pkg.IsStarlark = false
		}
	}
	return count, nil
}

// refuseBrokenBuilds reports every package with a BUILD that did not evaluate
// and that the output being written would run, and says whether there was one.
func refuseBrokenBuilds(packages []discovery.Package, wouldRun func(name string) bool) bool {
	refused := false
	for _, pkg := range packages {
		if pkg.EvalError != "" && wouldRun(pkg.Name) {
			refused = true
			io.WriteString(os.Stderr, "Error: not writing a plan that would run "+
				logtext.Inert(pkg.Name)+": "+pkg.EvalError+"\n")
		}
	}
	return refused
}
