package main

import (
	"errors"
	"path/filepath"
	"runtime"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	starlarkeval "github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/starlark"
)

// starlarkPanic is an evaluation that panicked in one package's BUILD file.
type starlarkPanic struct {
	name string
	err  *starlarkeval.PanicError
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
//	error               the file's lines; failed hears about it, and each
//	                    caller decides whether that may be run
//	panic               the walk stops and the panic is returned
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
			failed(pkg.Name, err)
			// Fall back to treating as shell BUILD.
			pkg.IsStarlark = false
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
			// checks in the validator, the same way the error path above does.
			pkg.IsStarlark = false
		}
	}
	return count, nil
}
